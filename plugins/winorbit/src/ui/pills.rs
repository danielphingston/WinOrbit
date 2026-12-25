//! The buttons at the bottom right. Where space is tight the less important ones shrink to
//! their icon.
use orbit_core::command::Panel;
use orbit_core::{Command, View};

use super::hud::Action;
use super::map::Map;
use super::places;
use super::world::Thing;

pub struct Pill {
    pub label: &'static str,
    pub glyph: Option<char>,
    pub on: bool,
    pub act: Action,
    /// Shows only the icon.
    pub small: bool,
}

/// The order in which they shrink. The layouts have no icons and stay.
const SHRINK: [&str; 7] =
    ["Settings", "File Explorer", "Task Manager", "Quick settings", "Notifications", "Type to search", "Options"];

impl Map {
    /// From right to left.
    pub fn pills(&self) -> Vec<Pill> {
        let pill = |label, glyph, act| Pill { label, glyph: Some(glyph), on: false, act, small: false };
        let place = |label, glyph, target| pill(label, glyph, Action::Open(Thing::Link(target)));
        let view = |v: View| {
            let act = Action::Run(Command::View { view: v });
            Pill { label: v.label(), glyph: None, on: self.cfg.view == v, act, small: false }
        };
        let mut out: Vec<Pill> = View::ALL.into_iter().rev().map(view).collect();
        out.push(Pill { on: self.menu.open && self.menu.options, ..pill("Options", '\u{E700}', Action::Options) });
        out.push(pill("Type to search", '\u{E721}', Action::Search));
        out.push(place("Settings", '\u{E713}', places::settings()));
        out.push(place("File Explorer", '\u{EC50}', places::file_explorer()));
        out.push(place("Task Manager", '\u{E9D9}', places::task_manager()));
        if self.barless {
            // What the bar had at its right end.
            let panel = |label, glyph, panel| pill(label, glyph, Action::Run(Command::Panel { panel }));
            out.push(panel("Notifications", '\u{EA8F}', Panel::Notifications));
            out.push(panel("Quick settings", '\u{E9E9}', Panel::QuickSettings));
        }
        out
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
        let pill = |label, glyph| Pill { label, glyph, on: false, act: Action::Home, small: false };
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
