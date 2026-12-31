//! Mouse wheel scrolling, zooming into previews, and stepping through views.
use std::time::Instant;

use orbit_core::{AltTabStyle, WheelMode, V2};

use super::Host;
use crate::ui::hud::Action;
use crate::ui::world::Thing;

impl Host {
    /// Over a text file that fills most of the view the wheel scrolls it. A turn that began as
    /// zooming goes on zooming, and one that reaches the end of the text does not start to.
    pub(super) fn wheel_reads(&mut self, notches: f64) -> bool {
        if self.map.palette.open || self.map.menu.open {
            return false;
        }
        let was = self.reading.1 && !self.fresh;
        let read = (self.fresh || was) && self.map.scroll_text(self.mouse, -notches * 3.0) || was;
        self.reading.1 = read;
        if read {
            self.settle = None;
            self.moving = true;
            if !std::mem::replace(&mut self.told, true) {
                self.say("Ctrl + wheel zooms, Esc goes back");
            }
        }
        read
    }

    pub(super) fn wheel(&mut self, notches: f64, sideways: bool) {
        if self.map.photo.open {
            let ctrl = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL.0 as i32) } < 0;
            if ctrl {
                self.map.photo.pinch(if notches > 0.0 { 1.15 } else { 1.0 / 1.15 }, 0.0, 0.0);
            } else {
                self.map.photo.step(if notches > 0.0 { -1 } else { 1 }, self.map.vp.w);
            }
            self.moving = true;
            return;
        }
        if self.map.palette.open {
            return self.move_selection(if notches > 0.0 { -1 } else { 1 });
        }
        if sideways {
            self.map.neighbour(if notches > 0.0 { -1 } else { 1 });
            self.moving = true;
            return;
        }
        if self.map.menu.open {
            if self.map.over_menu(self.mouse) {
                return;
            }
            self.map.menu.open = false;
        }
        let now = Instant::now();
        let inward = notches > 0.0;
        if inward && self.fresh && self.open_filling(self.mouse) {
            return;
        }
        let free = self.map.cfg.wheel_mode == WheelMode::Free;
        let at = if free { self.mouse } else { self.map.aimed(self.mouse) };
        match self.map.cfg.wheel_mode {
            WheelMode::Free => {}
            WheelMode::Settle => self.settle = Some((now + std::time::Duration::from_millis(170), inward)),
            WheelMode::Step => {
                // Touchpads send many small movements, which add up to one step.
                let (sum, last) = self.wheel;
                let fresh = last.elapsed().as_millis() > 350 || (sum > 0.0) != inward;
                let sum = if fresh { notches } else { sum + notches };
                self.wheel = (sum, now);
                if sum.abs() < 0.99 {
                    return;
                }
                self.wheel.0 = 0.0;
                self.moving = true;
                if !self.map.step_view(at, inward) && inward {
                    self.enter_window_at(at, 0.4);
                }
                return;
            }
        }
        self.map.limit_zoom(at);
        self.map.cam.wheel(notches * 0.34 * self.map.cfg.wheel_zoom, at);
        self.moving = true;
        // Zooming into a window far enough enters it.
        if inward {
            self.enter_window_at(at, 0.72);
        }
    }

    /// Opens the app, game, place or file at this point if the view has already closed in on
    /// it. The wheel has to pause first, so that zooming in fast never launches anything.
    pub(super) fn open_filling(&mut self, p: V2) -> bool {
        if !self.map.cfg.scroll_opens || self.map.cam.in_flight() || self.map.over_hud(p) {
            return false;
        }
        let Some(t) = self.map.filling(p) else { return false };
        self.settle = None;
        self.wheel.0 = 0.0;
        // Primary goes to an app that is already running.
        self.act(if matches!(t, Thing::App(_)) { Action::Primary(t) } else { Action::Open(t) });
        true
    }

    /// Enters the window whose preview is at this point if it covers this much of the view.
    pub(super) fn enter_window_at(&mut self, p: V2, cover: f64) {
        let Some(h) = self.map.hits.iter().rev().find(|h| h.rect.contains(p)) else { return };
        let Some(t) = h.thing.clone() else { return };
        // A workspace is entered as a whole, by the window at this point or else the topmost one.
        let r = self.map.world.picture_of(&t).map_or(h.rect, |r| self.map.cam.to_screen(r));
        if r.w > self.map.vp.w * cover {
            if let Some(w) = self.window_of(&t).or(self.map.world.front_of(&t)) {
                self.leave_by(Some(w), true, AltTabStyle::Fly, matches!(t, Thing::Dock(_)));
            }
        }
    }
}
