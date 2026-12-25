//! The power button at the foot of the clock and its menu.
use orbit_core::{Command, R, V2};

use super::cards::{Hit, Painter};
use super::hud::Action;
use super::map::Map;
use crate::sys::gfx::{Align, Font};
use crate::sys::menu::{item, Entry};

/// What ends everything that is open takes a second click, in a submenu of its own.
pub fn power_entries() -> Vec<Entry<Action>> {
    let run = |label: &str, c: Command| item(label, Action::Run(c));
    vec![
        run("Lock", Command::Lock),
        run("Sleep", Command::Sleep),
        Entry::Line,
        Entry::Sub("Restart".into(), vec![run("Restart now", Command::Restart)]),
        Entry::Sub("Shut down".into(), vec![run("Shut down now", Command::ShutDown)]),
    ]
}

impl Painter<'_> {
    /// In the gap of the gauges. `c` and `r` are the middle and the radius of the clock.
    pub fn power_button(&mut self, c: V2, r: f64) {
        let at = V2 { x: c.x, y: c.y + r * 0.89 };
        let back = self.c(self.t.border, 0.45);
        self.g.disc(at, r * 0.065, back);
        let ink = self.c(self.t.text2, 1.0);
        let px = r * 0.066;
        self.g.text("\u{E7E8}", Font::Icon, px, at.x, at.y - px * 0.5, px * 2.0, Align::Center, ink);
        // A little larger than it looks. No `thing`: there is nothing to zoom into.
        self.hits.push(Hit { rect: R::centered(at, r * 0.16, r * 0.15), act: Action::Power, thing: None });
    }
}

impl Map {
    pub fn power_menu(&mut self) {
        let Some(r) = self.hits.iter().rev().find(|h| h.act == Action::Power).map(|h| h.rect) else { return };
        // Below the button, or above it where the menu would not fit below. It is about this large.
        let (w, h) = (230.0 * self.s, 200.0 * self.s);
        let y = if r.bottom() + h < self.vp.h { r.bottom() } else { r.y };
        self.menu.open(V2 { x: r.center().x - w / 2.0, y }, false, power_entries());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_and_shut_down_take_a_second_click() {
        for e in power_entries() {
            if let Entry::Item(_, _, act) = e {
                assert!(matches!(act, Action::Run(Command::Lock | Command::Sleep)));
            }
        }
    }
}
