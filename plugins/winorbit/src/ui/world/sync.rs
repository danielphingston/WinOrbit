//! Building the clusters from the data and placing them.
use std::sync::Arc;

use orbit_core::layout::arrange;
use orbit_core::{Config, SpringRect, R};

use super::specs::{app_spec, dock_spec, game_spec, pin_spec, place_spec, recent_spec, running, window_spec};
use super::{Cluster, Sources, Spec, World, HUB};
use crate::data::steam::Library;
use crate::ui::places;
use crate::ui::{ago, bytes, plural};

impl World {
    /// Rebuilds goals from the data; what is on screen springs towards them.
    pub fn sync(&mut self, cfg: &Config, src: &Sources, now: i64) {
        let mut want: Vec<(Arc<str>, String, String, Vec<Spec>)> = vec![];
        want.push(("windows".into(), "Windows".into(), windows_note(src), src.windows.iter().map(window_spec).collect()));
        for d in &cfg.docks {
            let id = format!("dock:{}:{}", d.side.label(), d.command);
            want.push((id.into(), d.title.clone(), String::new(), vec![dock_spec(d, src)]));
        }
        let fixed = places::places(&self.home).iter().map(place_spec).collect();
        want.push(("places".into(), "Places".into(), String::new(), fixed));
        let pins = |group: Option<&str>| -> Vec<Spec> {
            cfg.pins.iter().filter(|p| p.group.as_deref() == group).map(|p| pin_spec(&p.title, &p.target, src)).collect()
        };
        let pinned = pins(None);
        want.push(("pinned".into(), "Pinned".into(), plural(pinned.len(), "place"), pinned));
        for g in &cfg.groups {
            let items = pins(Some(g));
            want.push((format!("group:{g}").into(), g.clone(), plural(items.len(), "item"), items));
        }
        if !src.apps.is_empty() {
            let running = src.apps.iter().filter(|a| running(a, &src.windows).is_some()).count();
            let note = format!("{} installed · {running} running", src.apps.len());
            want.push(("apps".into(), "Apps".into(), note, src.apps.iter().map(|x| app_spec(x, &src.windows, now)).collect()));
        }
        let lib = &src.library;
        if !lib.games.is_empty() {
            let shelf = |(i, s): (usize, &crate::data::steam::Shelf)| {
                let id: Arc<str> = format!("{i}:{}", s.title).into();
                s.games.iter().map(|&g| game_spec(&lib.games[g], id.clone(), now)).collect::<Vec<_>>()
            };
            let specs = lib.shelves.iter().enumerate().flat_map(shelf).collect();
            want.push(("games".into(), "Games".into(), games_note(lib, now), specs));
        }
        let pages = places::settings_pages().iter().map(place_spec).collect();
        want.push(("settings".into(), "Windows settings".into(), String::new(), pages));
        if !src.recents.is_empty() {
            let today = src.recents.iter().filter(|r| now - r.at < 86400).count();
            let specs = src.recents.iter().map(|r| recent_spec(r, now)).collect();
            want.push(("recent".into(), "Recent".into(), format!("{today} changed today"), specs));
        }

        let ids: Vec<(&str, usize)> = want.iter().map(|w| (&*w.0, w.3.len())).collect();
        let plan = arrange(cfg.view, self.aspect, &ids);
        self.bounds = plan.world;
        let held = self.held.clone();
        let placed = |id: &str, r: R| match &held {
            Some((h, to)) if **h == *id => *to,
            _ => cfg.place_of(id).unwrap_or(r),
        };
        self.hub_goal = placed(HUB, plan.hub);
        if self.hub.get().w == 0.0 {
            self.hub = SpringRect::at(plan.hub);
        }
        let mut old = std::mem::take(&mut self.clusters);
        for ((id, title, note, specs), goal) in want.into_iter().zip(plan.clusters) {
            let goal = placed(&id, goal);
            let mut c = match old.iter().position(|c| c.id == id) {
                Some(i) => old.swap_remove(i),
                None => Cluster { id, title: String::new(), note: String::new(), place: SpringRect::at(goal), goal, shelves: vec![], items: vec![] },
            };
            (c.title, c.note, c.goal) = (title, note, goal);
            c.sync_items(specs, cfg.view);
            self.clusters.push(c);
        }
    }
}

fn windows_note(src: &Sources) -> String {
    let min = src.windows.iter().filter(|w| w.minimized).count();
    match (src.windows.len(), min) {
        (0, _) => "nothing open".into(),
        (n, 0) => format!("{n} open"),
        (n, m) => format!("{n} open · {m} minimised"),
    }
}

fn games_note(lib: &Library, now: i64) -> String {
    let size: u64 = lib.games.iter().map(|g| g.bytes).sum();
    let installed = lib.games.iter().filter(|g| g.installed()).count();
    let mut s = format!("{} games · {installed} installed, {}", lib.games.len(), bytes(size));
    if let Some(g) = lib.games.first().filter(|g| g.last_played > 0) {
        s += &format!(" · {} {}", g.name, ago(now, g.last_played));
    }
    s
}
