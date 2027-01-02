//! The buttons at the bottom right. All but what a taskbar shows there (status.rs) fold away
//! behind the last one. Where space is tight the less important ones shrink to their icon.
use orbit_core::command::Panel;
use orbit_core::{Command, View, V2};

use super::hud::Action;
use super::map::Map;
use super::places;
use super::Col;
use super::world::Thing;

pub struct Pill {
    pub label: &'static str,
    pub glyph: Option<char>,
    pub on: bool,
    pub act: Action,
    /// Shows only the icon.
    pub small: bool,
    pub place: Place,
    /// Instead of the usual colour.
    pub ink: Option<Col>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// Folds away.
    Row,
    /// Stays, side by side on one background.
    Status,
    /// Stays, in the corner.
    Corner,
}

/// The order in which they shrink. The layouts have no icons and stay.
const SHRINK: [&str; 7] =
    ["Settings", "File Explorer", "Task Manager", "Quick settings", "Notifications", "Type to search", "Options"];

impl Map {
    /// From right to left.
    pub fn pills(&self) -> Vec<Pill> {
        let pill = |label, glyph, act| Pill { label, glyph: Some(glyph), on: false, act, small: false, place: Place::Row, ink: None };
        let place = |label, glyph, target| pill(label, glyph, Action::Open(Thing::Link(target)));
        let view = |v: View| {
            let act = Action::Run(Command::View { view: v });
            Pill { label: v.label(), glyph: None, on: self.cfg.view == v, act, small: false, place: Place::Row, ink: None }
        };
        let panel = |label, glyph, panel| pill(label, glyph, Action::Run(Command::Panel { panel }));
        let open = self.cfg.buttons_open;
        let (label, glyph) = if open { ("Fewer buttons", '\u{E76C}') } else { ("More buttons", '\u{E712}') };
        let more = pill(label, glyph, Action::Run(Command::Buttons { on: !open }));
        let mut out = vec![Pill { small: true, place: Place::Corner, ..more }];
        out.push(Pill { on: self.menu.open && self.menu.options, small: true, place: Place::Corner, ..pill("Options", '\u{E700}', Action::Options) });
        out.push(Pill { small: true, place: Place::Corner, ..pill("Pin", '\u{E710}', Action::AddPinMenu(None)) });
        out.push(Pill { small: true, place: Place::Corner, ..pill("Type to search", '\u{E721}', Action::Search) });
        out.extend(self.status());
        out.extend(View::ALL.into_iter().rev().map(view));
        out.push(place("Settings", '\u{E713}', places::settings()));
        out.push(place("File Explorer", '\u{EC50}', places::file_explorer()));
        out.push(place("Task Manager", '\u{E9D9}', places::task_manager()));
        if (self.barless || self.tray) && !self.cfg.status_icons {
            // What the bar had at its right end.
            out.push(panel("Notifications", '\u{EA8F}', Panel::Notifications));
            out.push(panel("Quick settings", '\u{E9E9}', Panel::QuickSettings));
        }
        out
    }

    /// The middle of the button for the tray icons, at its top.
    pub fn tray_button(&self) -> Option<V2> {
        let act = Action::Run(Command::Panel { panel: Panel::Tray });
        self.hud_hits.iter().find(|h| h.act == act).map(|h| V2 { x: h.rect.center().x, y: h.rect.y })
    }
}

/// Shrinks as many as needed to fit into `room`. `full` are the widths with text.
pub fn fit(pills: &mut [Pill], full: &[f64], icon: f64, gap: f64, room: f64) {
    let mut need: f64 = full.iter().map(|w| w + gap).sum();
    for label in SHRINK {
        if need <= room {
            return;
        }
        if let Some(i) = pills.iter().position(|p| p.label == label) {
            pills[i].small = true;
            need -= full[i] - icon;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_as_many_shrink_as_needed() {
        let pill = |label, glyph| Pill { label, glyph, on: false, act: Action::Home, small: false, place: Place::Row, ink: None };
        let small = |room: f64| {
            let mut p = [pill("Stellar", None), pill("Options", Some('a')), pill("Settings", Some('b'))];
            fit(&mut p, &[80.0, 80.0, 80.0], 30.0, 5.0, room);
            p.map(|p| p.small)
        };
        assert_eq!(small(255.0), [false, false, false]);
        assert_eq!(small(250.0), [false, false, true]);
        assert_eq!(small(180.0), [false, true, true]);
        assert_eq!(small(10.0), [false, true, true]);
    }
}
