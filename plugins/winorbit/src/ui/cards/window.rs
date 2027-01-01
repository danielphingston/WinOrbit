//! The card of an open window, with its caption and live preview.
use orbit_core::{smooth, R, V2};

use super::{Hit, Painter};
use crate::sys::gfx::{Align, Font};
use crate::sys::windows::{ThumbReq, Win};
use crate::ui::bytes;
use crate::ui::hud::Action;
use crate::ui::world::{in_place, preview_rect, Spec, Thing, CAPTION};

impl Painter<'_> {
    // ---- windows ----------------------------------------------------------------------

    pub(super) fn window(&mut self, sr: R, spec: &Spec, win: &Win) {
        let s = self.s;
        if in_place(&spec.thing, win) {
            return self.tile(sr, spec, win);
        }
        let live = preview_rect(sr, &spec.thing, win);
        let dock = matches!(spec.thing, Thing::Dock(_));
        let on = (self.selected == Some(win.hwnd) && !dock) || (self.selected.is_none() && self.hovered(&spec.thing));
        let cap = sr.h * CAPTION;
        let px = (cap * 0.5).min(19.0 * s);
        let isz = (cap * 0.72).min(30.0 * s);
        let y = live.y - cap * 0.5;

        if on {
            let c = self.c(self.t.accent, 0.1);
            self.g.fill(&live.inset(-7.0 * s), 9.0 * s, c);
        }
        let c = self.c(if on { self.t.accent } else { self.t.border }, if on { 1.0 } else { 0.7 });
        let edge = if on { 2.5 * s } else { 1.0 * s };
        self.g.stroke(&live.inset(-edge), 3.0 * s, edge, c);

        self.icon(spec.icon.as_ref(), &R::new(live.x, y - isz / 2.0, isz, isz), 1.0, &win.app);
        let mut right = live.right();
        if on && live.w > 120.0 * s || self.touch && live.w > 220.0 * s {
            let r = R::new(right - isz, y - isz / 2.0, isz, isz);
            let c = self.c(self.t.err, 0.18);
            self.g.fill(&r, isz * 0.25, c);
            let c = self.c(self.t.err, 1.0);
            let d = isz * 0.22;
            let m = r.center();
            let w = (isz * 0.07).max(1.2);
            self.g.line(V2 { x: m.x - d, y: m.y - d }, V2 { x: m.x + d, y: m.y + d }, w, c);
            self.g.line(V2 { x: m.x + d, y: m.y - d }, V2 { x: m.x - d, y: m.y + d }, w, c);
            // Fingers may miss it a little, as long as they stay off the preview.
            let r = if self.touch { R::new(r.x - 9.0 * s, r.y - 7.0 * s, r.w + 18.0 * s, r.h + 10.0 * s) } else { r };
            self.hits.push(Hit { rect: r, act: Action::Close(win.hwnd), thing: Some(spec.thing.clone()) });
            right -= isz * 1.3;
        }
        let stats = smooth(210.0, 300.0, live.w / s);
        if let Some(p) = self.tele.proc_for(&win.exe).filter(|_| stats > 0.02) {
            let busy = p.cpu >= 10.0;
            let label = format!("{:.0}%  {}", p.cpu, bytes(p.mem));
            let c = self.c(if busy { self.t.warn } else { self.t.muted }, stats);
            let w = self.g.text(&label, Font::Mono, px * 0.82, right, y - px * 0.54, live.w * 0.4, Align::Right, c);
            right -= w + px;
        }
        if win.minimized && live.w > 150.0 * s {
            let c = self.c(self.t.muted, 1.0);
            right -= self.g.text("minimised", Font::Body, px * 0.86, right, y - px * 0.58, live.w * 0.3, Align::Right, c) + px;
        }
        let x = live.x + isz * 1.3;
        let c = self.c(if on { self.t.text } else { self.t.text2 }, 1.0);
        self.g.text(&win.title, if on { Font::Bold } else { Font::Body }, px, x, y - px * 0.68, right - x, Align::Left, c);

        if self.fake_thumbs || (win.minimized && self.pictures.get(&win.hwnd) == Some(&false)) {
            let c = self.c(self.t.card_hi, 1.0);
            self.g.fill(&live, 0.0, c);
            let i = live.w.min(live.h) * 0.3;
            self.icon(spec.icon.as_ref(), &R::centered(live.center(), i, i), 0.9, &win.app);
        } else {
            let c = self.c(self.t.card, 1.0);
            self.g.fill(&live, 0.0, c);
            self.thumbs.push(ThumbReq { hwnd: win.hwnd, rect: live, alpha: self.alpha, dock, minimized: win.minimized });
        }
    }
}
