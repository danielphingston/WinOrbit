//! Minimised windows show the last picture Windows has of them. A few programs, Steam for one,
//! give theirs up and leave a flat area, which only the finished screen can tell. Those get
//! their icon back.
use std::time::Duration;

use super::{Host, Mode};
use crate::data::loader::Msg;
use crate::sys::windows::{is_flat, ThumbReq};

impl Host {
    /// Remembers where this frame puts the pictures that have not been looked at yet.
    pub(super) fn note_pictures(&mut self, want: &[ThumbReq]) {
        self.frames = self.frames.wrapping_add(1);
        let vp = self.map.vp;
        let clear = |t: &&ThumbReq| {
            let (a, b) = (t.rect.x >= 0.0 && t.rect.y >= 0.0, t.rect.right() <= vp.w && t.rect.bottom() <= vp.h);
            t.minimized && a && b && t.rect.w >= 60.0 && t.alpha > 0.99 && !self.map.pictures.contains_key(&t.hwnd)
        };
        self.unseen = want.iter().filter(clear).map(|t| (t.hwnd, t.rect)).collect();
    }

    /// Looks at them once the map has come to rest with nothing drawn over it.
    pub(super) fn check_pictures(&mut self) {
        let rests = self.mode == Mode::Shown && !self.moving && !self.dirty && self.fade >= 1.0;
        if !rests || self.unseen.is_empty() || self.map.hud_state().is_none() {
            return;
        }
        let (frame, mon) = (self.frames, self.mon);
        let look = std::mem::take(&mut self.unseen);
        self.map.assets.loader.task(move || {
            std::thread::sleep(Duration::from_millis(100)); // until the frame is on the screen
            let has = |r: orbit_core::R| !is_flat(orbit_core::R::new(r.x + mon.x, r.y + mon.y, r.w, r.h).scaled(0.7));
            Msg::Pictures(frame, look.into_iter().map(|(h, r)| (h, has(r))).collect())
        });
    }

    pub(super) fn pictures_seen(&mut self, frame: u32, seen: Vec<(isize, bool)>) {
        // If something was drawn meanwhile, that frame has noted them again.
        if frame == self.frames {
            self.map.pictures.extend(seen);
            self.dirty = true;
        }
    }
}
