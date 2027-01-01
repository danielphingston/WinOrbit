//! Type-to-search across everything on the map plus commands.
use std::collections::HashSet;

use orbit_core::{command, search, Command, Dock, Pin, Side, Target, Widget};

use super::hud::Action;
use super::world::{command_for, Body, Spec, Thing, World, APPS_FOLDER};
use crate::data::loader::{App, ImgSrc};
use crate::data::{ai, steam};

pub struct Found {
    pub title: String,
    pub sub: String,
    pub kind: &'static str,
    pub icon: Option<ImgSrc>,
    pub act: Action,
    pub at: Option<Thing>,
}

#[derive(Default)]
pub struct Palette {
    pub open: bool,
    pub text: String,
    pub found: Vec<Found>,
    pub sel: usize,
    /// Animated 0..1 visibility.
    pub show: orbit_core::Spring,
}

pub const MAX: usize = 9;

/// Text a query is matched against for map items.
pub fn matches(q: &str, s: &Spec) -> Option<f64> {
    let title = search::score(q, &s.title);
    // Windows are often looked up by application instead of title.
    // Settings pages list the words people look for.
    let sub = match s.body {
        Body::Window(_) => search::score(q, &s.sub).map(|x| x - 5.0),
        Body::Link if q.len() > 2 => search::score(q, &s.sub).filter(|x| *x >= 80.0).map(|x| x - 35.0),
        _ => None,
    };
    [title, sub].into_iter().flatten().reduce(f64::max)
}

impl Palette {
    pub fn open_with(&mut self, text: &str) {
        self.open = true;
        self.text = text.into();
        self.sel = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.text.clear();
        self.sel = 0;
    }

    pub fn update(&mut self, world: &World, apps: &[App], themes: &[(String, String)], widgets: &[Widget]) {
        let q = self.text.trim().to_lowercase();
        self.found.clear();
        if q.is_empty() {
            return;
        }
        let mut hits: Vec<(f64, Found)> = vec![];
        for (verb, side) in [("pin ", None), ("left ", Some(Side::Left)), ("right ", Some(Side::Right))] {
            if let Some(rest) = q.strip_prefix(verb).map(str::trim).filter(|r| !r.is_empty()) {
                hits.extend(place_hits(rest, side, world, apps));
            }
        }
        let mut seen = HashSet::new();
        for s in world.specs() {
            // Games stand on several shelves, and side apps are also in the window list.
            if matches!(s.thing, Thing::Dock(_)) || (matches!(s.thing, Thing::Game(_)) && seen.contains(&s.thing)) {
                continue;
            }
            let Some(score) = matches(&q, s) else { continue };
            let (kind, bonus) = match &s.body {
                Body::Window(_) => ("Window", 14.0),
                Body::App { runs, .. } => ("App", 6.0 + (*runs as f64 + 1.0).ln() * 1.5),
                Body::Folder => ("Folder", 5.0),
                Body::Game(_) => ("Game", 4.0),
                Body::Link if s.sub.is_empty() || matches!(s.icon, Some(ImgSrc::Glyph(_))) => ("Go to", 9.0),
                Body::Link => ("Pin", 8.0),
                Body::File { .. } => ("File", 2.0),
            };
            seen.insert(s.thing.clone());
            let act = match &s.thing {
                t @ (Thing::Window(_) | Thing::App(_)) => Action::Primary(t.clone()),
                t => Action::Open(t.clone()),
            };
            let f = Found { title: s.title.clone(), sub: s.sub.clone(), kind, icon: s.icon.clone(), act, at: Some(s.thing.clone()) };
            hits.push((score + bonus, f));
        }
        for (title, cmd, careful) in command::catalog(themes) {
            // Shutting down needs most of the word, not a stray letter.
            let ok = !careful || (q.len() >= 4 && title.to_lowercase().starts_with(&q));
            if let Some(score) = search::score(&q, &title).filter(|_| ok) {
                hits.push((score - 2.0, found(title, "Command", cmd)));
            }
        }
        for w in widgets {
            let label = super::widgets::get(&w.kind).label().to_lowercase();
            let side = w.side.label();
            let title = format!("Delete {label} ({side})");
            let alt = format!("Remove {label} ({side})");
            let score = [search::score(&q, &title), search::score(&q, &alt).map(|x| x - 2.0)].into_iter().flatten().reduce(f64::max);
            if let Some(score) = score {
                let sub = super::widgets::widget_snippet(w).unwrap_or_default();
                let at = Some(Thing::Cluster(format!("widget:{}", w.id).into()));
                hits.push((score - 1.0, Found { title, sub, kind: "Widget", icon: None, act: Action::Run(Command::RemoveWidget { id: w.id.clone() }), at }));
            }
        }
        if let Some((title, cmd)) = command::parse(&self.text, |p| std::path::Path::new(p).is_dir()) {
            hits.push((1000.0, found(title, "Command", cmd)));
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.found = hits.into_iter().map(|h| h.1).take(MAX).collect();
        let raw = self.text.trim();
        let looks_like_path = raw.contains(":\\") || raw.contains("://");
        if looks_like_path && !q.starts_with("pin ") {
            let target = Target::Open { command: raw.into(), args: vec![] };
            let open = Found {
                title: format!("Open {raw}"),
                sub: String::new(),
                kind: "Open",
                icon: None,
                act: Action::Open(Thing::Link(target)),
                at: None,
            };
            self.found.insert(0, open);
        }
        if ai::enabled() {
            let ask = Found {
                title: format!("Ask AI: {raw}"),
                sub: String::new(),
                kind: "AI",
                icon: None,
                act: Action::Ask(raw.into()),
                at: None,
            };
            self.found.truncate(MAX - 1);
            self.found.push(ask);
        }
        self.sel = self.sel.min(self.found.len().saturating_sub(1));
    }
}

/// A pin for something on the map. None for things that cannot be opened again later.
pub fn pin_of(s: &Spec, apps: &[App]) -> Option<Pin> {
    let open = |command: String| Target::Open { command, args: vec![] };
    let target = match (&s.thing, &s.body) {
        (Thing::App(id), _) => open(format!("{APPS_FOLDER}{id}")),
        (Thing::Folder(p), _) => Target::Folder { path: p.to_string() },
        (Thing::File(p), _) => open(p.to_string()),
        (Thing::Game(id), _) => open(steam::launch_url(*id)),
        (Thing::Link(t), _) => t.clone(),
        (Thing::Dock(c), _) => open(c.to_string()),
        (Thing::Window(_), Body::Window(w)) => open(command_for(w, apps)),
        _ => return None,
    };
    let title = if let Body::Window(w) = &s.body { w.app.to_string() } else { s.title.clone() };
    Some(Pin { title, target, group: None })
}

/// A place beside home for an app or the app behind a window.
pub fn dock_of(s: &Spec, side: Side, apps: &[App]) -> Option<Dock> {
    if !matches!(s.thing, Thing::App(_) | Thing::Window(_) | Thing::Dock(_)) {
        return None;
    }
    match pin_of(s, apps)? {
        Pin { title, target: Target::Open { command, .. }, .. } => Some(Dock { side, title, command }),
        _ => None,
    }
}

/// "pin zen", "left zen": everything on the map that matches, as something to pin or place.
fn place_hits(q: &str, side: Option<Side>, world: &World, apps: &[App]) -> Vec<(f64, Found)> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for s in world.specs() {
        let Some(score) = matches(q, s) else { continue };
        let (title, act, key) = match side {
            None => {
                let Some(pin) = pin_of(s, apps) else { continue };
                let key = format!("{:?}", pin.target);
                (format!("Pin {}", pin.title), Command::Pin { pin }, key)
            }
            Some(side) => {
                let Some(dock) = dock_of(s, side, apps) else { continue };
                let key = dock.command.clone();
                (format!("Always show {} on the {}", dock.title, side.label()), Command::Dock { dock }, key)
            }
        };
        if seen.insert(key) {
            let f = Found { title, sub: String::new(), kind: "Add", icon: s.icon.clone(), act: Action::Run(act), at: None };
            out.push((500.0 + score, f));
        }
    }
    out
}

fn found(title: String, kind: &'static str, cmd: Command) -> Found {
    Found { title, sub: String::new(), kind, icon: None, act: Action::Run(cmd), at: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbit_core::Config;

    #[test]
    fn palette_finds_delete_commands_for_existing_widgets() {
        let mut cfg = Config::default();
        let nid = cfg.add_widget("note", Side::Left, "Sticky Note");
        let tid = cfg.add_widget("todo", Side::Right, "To-Do");
        let world = World::new(16.0 / 9.0);
        let mut p = Palette::default();

        p.open_with("delete sticky");
        p.update(&world, &[], &[], &cfg.widgets);
        assert!(p.found.iter().any(|f| f.act == Action::Run(Command::RemoveWidget { id: nid.clone() })));

        p.open_with("remove to-do");
        p.update(&world, &[], &[], &cfg.widgets);
        assert!(p.found.iter().any(|f| f.act == Action::Run(Command::RemoveWidget { id: tid.clone() })));
    }
}
