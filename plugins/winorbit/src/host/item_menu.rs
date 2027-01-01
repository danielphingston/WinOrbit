//! The right-click menus of cards and blocks.
use orbit_core::{Command, Side, V2};

use super::Host;
use crate::data::{album, files};
use crate::sys::menu::{item, Entry};
use crate::ui::hud::Action;
use crate::ui::{palette, pin_menu};
use crate::ui::world::{Spec, Thing};

impl Host {
    /// Right-click menu of the card under the cursor. False when there is none, or when a
    /// non-pin block or card fills the view, where a right-click means "back".
    pub(super) fn item_menu(&mut self, p: V2) -> bool {
        let vp = self.map.vp;
        let on_block = |t: Option<&Thing>| matches!(t, Some(Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)));
        if self.map.hit(p).is_some_and(|h| matches!(h.act, Action::Widget(_)) || on_block(h.thing.as_ref())) {
            return self.block_menu(p);
        }
        let Some((t, r)) = self.map.hit(p).and_then(|h| Some((h.thing.clone()?, h.rect))) else { return false };
        if r.w > vp.w * 0.6 || r.h > vp.h * 0.6 || matches!(t, Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)) {
            return false;
        }
        let Some(spec) = self.map.spec_for(&t) else { return false };
        let m = self.card_entries(&t, &spec);
        self.map.hover = Some(t);
        self.map.menu.open(p, false, m);
        true
    }

    fn block_menu(&mut self, p: V2) -> bool {
        let on = self.map.hit(p).and_then(|h| h.thing.clone()).or_else(|| self.map.cluster_at(p).map(Thing::Cluster));
        let id = self.map.block(p).or_else(|| match &on {
            // Allow right-clicking inside a zoomed-in Pinned/pin-group or widget block.
            Some(Thing::Cluster(id)) if pin_menu::pin_group_of(id).is_some() || crate::ui::widgets::widget_id_of(id).is_some() => Some(id.clone()),
            _ => None,
        });
        let Some(id) = id else { return false };
        let m = self.map.block_entries(&id, on.as_ref());
        self.map.menu.open(p, false, m);
        self.map.menu.block = Some((id, on));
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
            m.push(item("Browse photos and files", Action::ViewFolder(p.clone())));
            m.push(item("Open terminal here", Action::Terminal(p.clone())));
        }
        m.push(Entry::Line);
        m.extend(pin_menu::card_pin_entries(cfg, apps, t, spec));
        for side in [Side::Left, Side::Right] {
            if let Some(dock) = palette::dock_of(spec, side, apps) {
                let on = cfg.docks.iter().any(|d| d.side == side && d.command == dock.command);
                let label = format!("Always show on the {}", side.label());
                let c = if on { Command::Undock { command: dock.command } } else { Command::Dock { dock } };
                m.push(Entry::Item(label, on, Action::Run(c)));
            }
        }
        if let Thing::File(p) = t {
            if album::kind(p).is_some() {
                m[0] = item("View in home", Action::ViewPhoto(p.clone()));
                m.insert(1, item("Open in default app", Action::OpenExternal(p.clone())));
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
            let halves = [("Left half", Side::Left), ("Right half", Side::Right)];
            m.push(Entry::Sub("Split screen".into(), halves.map(|(l, side)| item(l, Action::Split(h, side))).into()));
            m.push(item("Close window", Action::Close(h)));
        }
        m
    }
}
