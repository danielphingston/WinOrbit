//! A window in the picture of its workspace: at its place, as large as it is there.
use orbit_core::{smooth, R};

use super::Painter;
use crate::sys::gfx::{Align, Font};
use crate::sys::windows::{ThumbReq, Win};
use crate::ui::world::{reduced, Spec};

impl Painter<'_> {
    pub(super) fn tile(&mut self, sr: R, spec: &Spec, win: &Win) {
        let on = self.selected == Some(win.hwnd) || (self.selected.is_none() && self.hovered(&spec.thing));
        let seen = win.seen();
        match win.space.as_ref().and_then(|s| s.tab) {
            Some((_, false)) => return self.tab(sr, spec, win, on, false),
            Some((title, true)) => self.tab(reduced(title, seen, sr), spec, win, on, true),
            None => {}
        }
        // The preview covers whatever is drawn here, so the outline takes a little from it. None is left
        // where the camera comes close, as the preview then has to cover the window itself.
        let edge = if on { 2.5 * self.s * (1.0 - smooth(0.5, 0.9, sr.w / seen.w.max(1.0))) } else { 0.0 };
        let live = sr.inset(edge.min(sr.w * 0.1));
        let c = self.c(if on { self.t.accent } else { self.t.card_hi }, 1.0);
        self.g.fill(&sr, 0.0, c);
        if self.fake_thumbs {
            let c = self.c(self.t.card_hi, 1.0);
            self.g.fill(&live, 0.0, c);
            let i = live.w.min(live.h) * 0.3;
            self.icon(spec.icon.as_ref(), &R::centered(live.center(), i, i), 0.9, &win.app);
        } else {
            self.thumbs.push(ThumbReq { hwnd: win.hwnd, rect: live, alpha: self.alpha, dock: false, minimized: false });
        }
    }

    /// The title of a tab, as orbit-wm shows it over the one in front; or the icon of a window that has no room.
    fn tab(&mut self, r: R, spec: &Spec, win: &Win, on: bool, front: bool) {
        if r.w < r.h * 1.5 {
            if on {
                let c = self.c(self.t.accent, 0.5);
                self.g.fill(&r.inset(-r.h * 0.12), r.h * 0.2, c);
            }
            return self.icon(spec.icon.as_ref(), &r, 1.0, &win.app);
        }
        let c = self.c(if on || front { self.t.accent } else { self.t.card_hi }, if on { 1.0 } else if front { 0.6 } else { 0.9 });
        self.g.fill(&r.inset(r.h * 0.04), r.h * 0.15, c);
        let size = r.h * 0.7;
        if size < 5.0 * self.s {
            return; // nothing to be read
        }
        let icon = R::new(r.x + r.h * 0.2, r.center().y - size / 2.0, size, size);
        self.icon(spec.icon.as_ref(), &icon, 1.0, &win.app);
        let (x, px) = (icon.right() + r.h * 0.25, r.h * 0.52);
        let c = self.c(if on || front { self.t.bg } else { self.t.text }, 1.0);
        self.g.text(&win.title, Font::Body, px, x, r.center().y - px * 0.68, r.right() - x, Align::Left, c);
    }
}
