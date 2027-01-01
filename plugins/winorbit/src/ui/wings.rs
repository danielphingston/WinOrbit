//! The tabs at both sides that lead to the widgets beside home.
use orbit_core::R;

use super::a;
use super::cards::Hit;
use super::hud::Action;
use super::map::Map;
use crate::sys::gfx::{Align, Font, Gfx};

impl Map {
    /// Subtle edge chevrons for jumping between Home and populated Left/Right off-screen widget wings.
    pub(super) fn draw_wing_tabs(&mut self, g: &mut Gfx) {
        if self.palette.open || self.menu.open {
            return;
        }
        let has_l = self.cfg.widgets.iter().any(|w| w.side == orbit_core::Side::Left);
        let has_r = self.cfg.widgets.iter().any(|w| w.side == orbit_core::Side::Right);
        if !has_l && !has_r {
            return;
        }
        let (s, t, vp, pw) = (self.ui(), self.theme_now(), self.vp, self.world.bounds.w.max(1.0));
        let dx = self.cam.c.x - self.cam.home().0.x;
        let on_left = dx < -pw * 0.45;
        let on_right = dx > pw * 0.45;
        let (w, h) = (26.0 * s, 56.0 * s);
        let cy = vp.center().y - h * 0.5;
        let tab = |g: &mut Gfx, hits: &mut Vec<Hit>, r: R, ch: &str, act: Action, ptr: orbit_core::V2| {
            let hi = r.contains(ptr);
            g.fill(&r, 10.0 * s, a(t.card, if hi { 0.92 } else { 0.55 }));
            g.stroke(&r, 10.0 * s, s, a(if hi { t.accent } else { t.border }, if hi { 0.85 } else { 0.45 }));
            g.text(ch, Font::Bold, 20.0 * s, r.center().x, r.center().y - 14.5 * s, r.w, Align::Center, if hi { t.accent } else { t.text2 });
            hits.push(Hit { rect: r, act, thing: None });
        };
        if on_right {
            tab(g, &mut self.hud_hits, R::new(8.0 * s, cy, w, h), "‹", Action::Home, self.pointer);
        } else if has_l && !on_left {
            tab(g, &mut self.hud_hits, R::new(8.0 * s, cy, w, h), "‹", Action::Wing(orbit_core::Side::Left), self.pointer);
        }
        if on_left {
            tab(g, &mut self.hud_hits, R::new(vp.w - w - 8.0 * s, cy, w, h), "›", Action::Home, self.pointer);
        } else if has_r && !on_right {
            tab(g, &mut self.hud_hits, R::new(vp.w - w - 8.0 * s, cy, w, h), "›", Action::Wing(orbit_core::Side::Right), self.pointer);
        }
    }
}
