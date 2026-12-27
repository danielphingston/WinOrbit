//! Alt+Tab: moving the highlight through the open windows.
use std::time::Instant;

use orbit_core::AltTabStyle;

use super::{Host, Mode};
use crate::ui::world::{Thing, WINDOWS};

/// An Alt+Tab in progress.
pub(super) struct Switching {
    since: Instant,
    /// The user moved the highlight, so letting go means that window.
    picked: bool,
}

/// Holding Alt this long, with the map at rest, means looking around rather than switching.
const HOLD: f64 = 0.6;

impl Switching {
    /// Alt has been held long enough to look around, without picking a window.
    pub(super) fn held(&self) -> bool {
        !self.picked && self.since.elapsed().as_secs_f64() > HOLD
    }
}

impl Host {
    /// Highlights the window `d` steps from the one the user came from.
    pub(super) fn start_switching(&mut self, d: i32) {
        self.map.menu.open = false; // the button for it may be part of a controller's Alt+Tab
        let order: Vec<isize> = self.map.src.windows.iter().map(|w| w.hwnd).collect();
        if order.is_empty() {
            self.map.cam.fly_home();
        } else {
            let start = self.came_from.and_then(|c| order.iter().position(|h| *h == c)).map_or(-1, |i| i as i32);
            let start = if start < 0 && d < 0 { 0 } else { start };
            self.map.selected = Some(order[(start + d).rem_euclid(order.len() as i32) as usize]);
            self.map.staying = false;
            self.switching = Some(Switching { since: Instant::now(), picked: false });
            self.map.fly_to(&Thing::Cluster(WINDOWS.into()));
        }
    }

    pub(super) fn alt_tab(&mut self, d: i32) {
        match (self.mode, self.map.selected) {
            (Mode::Shown, Some(sel)) => {
                let order: Vec<isize> = self.map.src.windows.iter().map(|w| w.hwnd).collect();
                let i = order.iter().position(|h| *h == sel).unwrap_or(0) as i32;
                self.map.staying = false;
                if let Some(s) = &mut self.switching {
                    s.picked = true;
                }
                if !order.is_empty() {
                    self.map.selected = Some(order[(i + d).rem_euclid(order.len() as i32) as usize]);
                }
                self.dirty = true;
            }
            _ => self.summon(Some(d)),
        }
    }

    /// `chosen` is false when Alt+Tab was cancelled.
    pub(super) fn alt_tab_end(&mut self, chosen: bool) {
        if let Some(sel) = self.map.selected.take() {
            if !chosen || !self.map.staying {
                let to = if chosen { Some(sel) } else { self.came_from };
                self.leave_by(to, true, self.map.cfg.alt_tab_style, false);
            }
            self.end_switching();
            self.dirty = true;
        }
    }

    pub(super) fn end_switching(&mut self) {
        self.switching = None;
        self.dirty |= std::mem::take(&mut self.map.staying);
    }

    /// Closes the map without having chosen anything, the way it came.
    pub(super) fn go_back(&mut self) {
        self.leave_by(self.came_from, true, AltTabStyle::Fly, self.came_from == self.from_pin);
    }
}
