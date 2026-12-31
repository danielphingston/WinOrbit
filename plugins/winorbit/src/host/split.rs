//! Two windows side by side.
use orbit_core::{AltTabStyle, Side};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};

use super::Host;
use crate::data::loader::Msg;
use crate::sys::windows::monitor_at;
use crate::sys::{shellkeys, tiling};

/// The window preview the camera is flying into.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Dive {
    pub(super) hwnd: isize,
    /// Its preview beside home rather than the one among all windows.
    pub(super) dock: bool,
}

impl Host {
    /// Puts a window on one half of the screen, and the one that was in front before the map on the other.
    pub(super) fn split(&mut self, h: isize, side: Side) {
        if tiling::running() {
            return self.say("Tiling already places the windows. Win+Shift+arrows move them");
        }
        let other = self.came_from.filter(|o| *o != h);
        let work = monitor_at(unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY) }).1;
        self.map.assets.loader.task(move || {
            shellkeys::split(h, other, side == Side::Left, work);
            Msg::Done(Ok(String::new()))
        });
        // The preview would land where the window was, so the map only fades.
        self.leave_by(Some(h), true, AltTabStyle::Fade, false);
    }
}
