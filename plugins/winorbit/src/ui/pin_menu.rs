//! Menus for adding apps/folders/files to pin groups and moving pins between groups.
use std::collections::HashSet;
use std::sync::Arc;

use orbit_core::{Command, Config, Pin, Target};

use super::hud::Action;
use super::map::Map;
use super::palette;
use super::world::{command_for, pin_thing, Spec, Thing, APPS_FOLDER};
use crate::data::loader::App;
use crate::sys::menu::{item, Entry};

/// Maps a block id (`"pinned"` or `"group:<name>"`) to its pin-group key (`None` = Pinned).
pub fn pin_group_of(block_id: &str) -> Option<Option<Arc<str>>> {
    if block_id == "pinned" {
        Some(None)
    } else {
        block_id.strip_prefix("group:").map(|g| Some(g.into()))
    }
}

pub fn group_label(group: Option<&str>) -> &str {
    group.unwrap_or("Pinned")
}

/// Menu rows for adding items directly into `group` (`None` = Pinned).
pub fn add_to_group_entries(map: &Map, group: Option<Arc<str>>) -> Vec<Entry<Action>> {
    add_to_group_inner(map, group, true)
}

fn add_to_group_inner(map: &Map, group: Option<Arc<str>>, include_groups: bool) -> Vec<Entry<Action>> {
    let mut m = vec![
        item("Add folder…", Action::PickFolder(group.clone())),
        item("Add file or program…", Action::PickFile(group.clone())),
    ];
    let apps = app_picker_entries(&map.cfg, &map.src.apps, group.as_deref());
    if !apps.is_empty() {
        m.push(Entry::Sub("Add app".into(), apps));
    }
    let wins = window_picker_entries(&map.cfg, &map.src.windows, &map.src.apps, group.as_deref());
    if !wins.is_empty() {
        m.push(Entry::Sub("Add open app".into(), wins));
    }
    m.push(Entry::Sub("Quick places & tools".into(), quick_place_entries(&map.cfg, &map.world.home, group.as_deref())));
    if include_groups && group.is_none() {
        if !map.cfg.groups.is_empty() {
            let groups: Vec<Entry<Action>> = map
                .cfg
                .groups
                .iter()
                .map(|g| Entry::Sub(g.clone(), add_to_group_inner(map, Some(g.as_str().into()), false)))
                .collect();
            m.push(Entry::Line);
            m.push(Entry::Sub("Add to group".into(), groups));
        }
        m.push(Entry::Line);
        m.push(Entry::Sub("Widgets (Notes, To-Do)".into(), super::widgets::manage_widget_submenu(&map.cfg)));
    }
    m.push(Entry::Line);
    m.push(item("New pin group…", Action::Type("group ")));
    m
}

fn quick_place_entries(cfg: &Config, home: &str, group: Option<&str>) -> Vec<Entry<Action>> {
    let mut targets: Vec<(String, Target)> =
        super::places::places(home).into_iter().map(|p| (p.title.into(), p.target)).collect();
    for (title, cmd) in [("Notepad", "notepad.exe"), ("Calculator", "calc.exe"), ("Paint", "mspaint.exe")] {
        targets.push((title.into(), Target::Open { command: cmd.into(), args: vec![] }));
    }
    targets
        .into_iter()
        .map(|(title, target)| {
            let already = cfg.pins.iter().any(|p| p.group.as_deref() == group && p.target == target);
            let pin = Pin { title: title.clone(), target, group: group.map(str::to_string) };
            Entry::Item(title, already, Action::Run(Command::Pin { pin }))
        })
        .collect()
}

/// Builds the "Add app" submenu: most-used apps at top, plus alphabetical chunks for larger lists.
fn app_picker_entries(cfg: &Config, apps: &[App], group: Option<&str>) -> Vec<Entry<Action>> {
    if apps.is_empty() {
        return vec![];
    }
    let make = |a: &App| {
        let target = Target::Open { command: format!("{APPS_FOLDER}{}", a.id), args: vec![] };
        let already = cfg.pins.iter().any(|p| p.group.as_deref() == group && p.target == target);
        let pin = Pin { title: a.name.clone(), target, group: group.map(str::to_string) };
        Entry::Item(a.name.clone(), already, Action::Run(Command::Pin { pin }))
    };
    const TOP: usize = 12;
    let mut out: Vec<Entry<Action>> = apps.iter().take(TOP).map(make).collect();
    if apps.len() > TOP {
        let mut sorted: Vec<&App> = apps.iter().collect();
        sorted.sort_by_key(|a| a.name.to_lowercase());
        out.push(Entry::Line);
        for chunk in sorted.chunks(16) {
            let first = chunk.first().and_then(|a| a.name.chars().next()).unwrap_or('A').to_ascii_uppercase();
            let last = chunk.last().and_then(|a| a.name.chars().next()).unwrap_or('Z').to_ascii_uppercase();
            let title = if first == last { format!("Apps ({first})") } else { format!("Apps ({first}–{last})") };
            out.push(Entry::Sub(title, chunk.iter().copied().map(make).collect()));
        }
    }
    out.push(Entry::Line);
    out.push(item("Search to pin…", Action::Type("pin ")));
    out
}

fn window_picker_entries(cfg: &Config, wins: &[crate::sys::windows::Win], apps: &[App], group: Option<&str>) -> Vec<Entry<Action>> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for w in wins {
        let cmd = command_for(w, apps);
        if !seen.insert(cmd.to_lowercase()) {
            continue;
        }
        let target = Target::Open { command: cmd, args: vec![] };
        let already = cfg.pins.iter().any(|p| p.group.as_deref() == group && p.target == target);
        let pin = Pin { title: w.app.to_string(), target, group: group.map(str::to_string) };
        out.push(Entry::Item(w.app.to_string(), already, Action::Run(Command::Pin { pin })));
        if out.len() >= 14 {
            break;
        }
    }
    out
}

/// Pin / Move-to-group / Unpin entries for a card's right-click menu.
pub fn card_pin_entries(cfg: &Config, apps: &[App], t: &Thing, spec: &Spec) -> Vec<Entry<Action>> {
    let mut out = vec![];
    if let Some(existing) = cfg.pins.iter().find(|p| pin_thing(&p.target) == *t) {
        let mut dests = vec![Entry::Item("Pinned".into(), existing.group.is_none(), Action::MovePin(t.clone(), None))];
        for g in &cfg.groups {
            let here = existing.group.as_deref() == Some(g.as_str());
            dests.push(Entry::Item(g.clone(), here, Action::MovePin(t.clone(), Some(g.as_str().into()))));
        }
        dests.push(Entry::Line);
        dests.push(item("New group…", Action::Type("group ")));
        out.push(Entry::Sub("Move to group".into(), dests));
        out.push(item("Unpin", Action::UnpinTarget(t.clone())));
        return out;
    }
    if let Some(pin) = palette::pin_of(spec, apps) {
        out.push(item("Pin to Pinned", Action::Run(Command::Pin { pin: pin.clone() })));
        let mut groups: Vec<Entry<Action>> = cfg
            .groups
            .iter()
            .map(|g| {
                let pin = Pin { group: Some(g.clone()), ..pin.clone() };
                item(g.clone(), Action::Run(Command::Pin { pin }))
            })
            .collect();
        if !groups.is_empty() {
            groups.push(Entry::Line);
        }
        groups.push(item("New group…", Action::Type("group ")));
        out.push(Entry::Sub("Pin to group".into(), groups));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_pin_block_ids_to_groups() {
        assert_eq!(pin_group_of("pinned"), Some(None));
        assert_eq!(pin_group_of("group:Dev").as_ref().and_then(|g| g.as_deref()), Some("Dev"));
        assert_eq!(pin_group_of("apps"), None);
    }

    #[test]
    fn app_picker_chunks_large_lists_and_ticks_already_pinned() {
        let apps: Vec<App> = (0..20)
            .map(|i| App { name: format!("App{:02}", i), id: format!("id.{i}").into(), runs: 20 - i, last: 0 })
            .collect();
        let mut cfg = Config::default();
        cfg.pin(Pin {
            title: "App00".into(),
            target: Target::Open { command: format!("{APPS_FOLDER}id.0"), args: vec![] },
            group: Some("Work".into()),
        });
        let rows = app_picker_entries(&cfg, &apps, Some("Work"));
        assert!(matches!(rows.first(), Some(Entry::Item(name, true, _)) if name == "App00"));
        assert!(rows.iter().any(|e| matches!(e, Entry::Sub(label, _) if label.starts_with("Apps ("))));
    }
}
