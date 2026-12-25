//! The right-click menus of cards and blocks.
use orbit_core::{Command, Side, V2};

use super::Host;
use crate::data::files;
use crate::sys::menu::{item, Entry};
use crate::ui::hud::Action;
use crate::ui::palette;
use crate::ui::power::power_entries;
use crate::ui::world::{pin_thing, Body, Spec, Thing, HUB};

impl Host {
    /// Right-click menu of the card under the cursor. False when there is none, or when the
    /// card fills the view, where a right-click means "back".
    pub(super) fn item_menu(&mut self, p: V2) -> bool {
        let vp = self.map.vp;
        let on_block = |t: Option<&Thing>| matches!(t, Some(Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)));
        if on_block(self.map.hit(p).and_then(|h| h.thing.as_ref())) {
            return self.block_menu(p);
        }
        let Some((t, r)) = self.map.hit(p).and_then(|h| Some((h.thing.clone()?, h.rect))) else { return false };
        if r.w > vp.w * 0.6 || r.h > vp.h * 0.6 || matches!(t, Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)) {
            return false;
        }
        let known = self.map.world.items().find(|i| i.spec.thing == t).map(|i| i.spec.clone());
        // Cards inside folders are not part of the world itself.
        let spec = known.or_else(|| match &t {
            Thing::Folder(path) | Thing::File(path) => Some(Spec {
                title: path.rsplit('\\').next().unwrap_or(path).into(),
                thing: t.clone(),
                sub: String::new(),
                icon: None,
                body: Body::Link,
                shelf: None,
            }),
            _ => None,
        });
        let Some(spec) = spec else { return false };
        let m = self.card_entries(&t, &spec);
        self.map.hover = Some(t);
        self.map.menu.open(p, false, m);
        true
    }

    fn block_menu(&mut self, p: V2) -> bool {
        let Some(id) = self.map.block(p) else { return false };
        let moved = self.map.cfg.place_of(&id).is_some();
        let mut m = vec![item("Larger", Action::Scale(id.clone(), 1.2)), item("Smaller", Action::Scale(id.clone(), 1.0 / 1.2))];
        if moved {
            m.push(item("Reset size and position", Action::ResetBlock(id.clone())));
        }
        m.push(Entry::Line);
        m.push(item("Reset all blocks", Action::Run(Command::ResetBlocks)));
        if &*id == HUB {
            m.push(Entry::Line);
            m.push(Entry::Sub("Power".into(), power_entries()));
        }
        self.map.menu.open(p, false, m);
        true
    }

    fn card_entries(&self, t: &Thing, spec: &Spec) -> Vec<Entry<Action>> {
        let cfg = &self.map.cfg;
        let apps = &self.map.src.apps;
        let mut m = vec![item(if self.window_of(t).is_some() { "Go to window" } else { "Open" }, Action::Primary(t.clone()))];
        if matches!(t, Thing::Folder(_) | Thing::File(_) | Thing::Game(_)) {
            m[0] = item("Open", Action::Open(t.clone()));
        }
        if let Thing::Folder(p) = t {
            m.push(item("Open terminal here", Action::Terminal(p.clone())));
        }
        m.push(Entry::Line);
        let pinned = cfg.pins.iter().any(|p| pin_thing(&p.target) == *t);
        if pinned {
            m.push(item("Unpin", Action::Unpin));
        } else if let Some(pin) = palette::pin_of(spec, apps) {
            m.push(item("Pin", Action::Run(Command::Pin { pin: pin.clone() })));
            if !cfg.groups.is_empty() {
                let into = |g: &String| {
                    let pin = orbit_core::Pin { group: Some(g.clone()), ..pin.clone() };
                    item(g.clone(), Action::Run(Command::Pin { pin }))
                };
                m.push(Entry::Sub("Pin to group".into(), cfg.groups.iter().map(into).collect()));
            }
        }
        for side in [Side::Left, Side::Right] {
            if let Some(dock) = palette::dock_of(spec, side, apps) {
                let on = cfg.docks.iter().any(|d| d.side == side && d.command == dock.command);
                let label = format!("Always show on the {}", side.label());
                let c = if on { Command::Undock { command: dock.command } } else { Command::Dock { dock } };
                m.push(Entry::Item(label, on, Action::Run(c)));
            }
        }
        if let Thing::File(p) = t {
            if files::is_picture(p) {
                m.push(Entry::Line);
                m.push(item("Set as WinOrbit wallpaper", Action::Run(Command::Wallpaper { path: Some(p.to_string()) })));
                m.push(item("Set as Windows wallpaper", Action::WindowsWallpaper(p.clone())));
            }
        }
        if let Some(h) = self.window_of(t) {
            m.push(Entry::Line);
            m.push(item("Close window", Action::Close(h)));
        }
        m
    }
}
