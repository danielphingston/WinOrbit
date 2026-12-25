//! Pieces the cards share: icon, button, outline and rows of facts.
use orbit_core::R;

use super::{Hit, Painter};
use crate::data::loader::ImgSrc;
use crate::sys::gfx::{Align, Font};
use crate::ui::hud::Action;
use crate::ui::world::Thing;

impl Painter<'_> {
    pub fn icon(&mut self, src: Option<&ImgSrc>, r: &R, alpha: f64, fallback: &str) {
        if let Some(ImgSrc::Glyph(ch)) = src {
            let c = self.c(self.t.accent, 0.95 * alpha);
            let px = r.h * 0.74;
            self.g.text(ch.encode_utf8(&mut [0; 4]), Font::Icon, px, r.center().x, r.center().y - px * 0.5, r.w * 2.0, Align::Center, c);
            return;
        }
        if let Some((img, fade)) = src.and_then(|s| self.assets.image(s, r.w)) {
            self.g.draw_image(img, r, 0.0, fade * (alpha * self.alpha) as f32);
            return;
        }
        if src.is_some_and(|s| !self.assets.missing(s)) {
            let c = self.c(self.t.muted, 0.12 * alpha); // still loading
            return self.g.fill(&r.inset(r.w * 0.08), r.w * 0.2, c);
        }
        // Monogram for things without an icon.
        let c = self.c(self.t.accent3, 0.22 * alpha);
        self.g.fill(r, r.w * 0.24, c);
        let ch: String = fallback.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let c = self.c(self.t.text, 0.85 * alpha);
        self.g.text(&ch, Font::Bold, r.h * 0.5, r.center().x, r.y + r.h * 0.17, r.w * 2.0, Align::Center, c);
    }

    pub(super) fn button(&mut self, label: &str, right: f64, y: f64, px: f64, alpha: f64, act: Action) -> f64 {
        let w = self.g.text_width(label, Font::Bold, px) + px * 1.6;
        let r = R::new(right - w, y, w, px * 2.0);
        if alpha > 0.02 {
            let c = self.c(self.t.accent, 0.16 * alpha);
            self.g.fill(&r, px * 0.5, c);
            let c = self.c(self.t.accent, alpha);
            self.g.text(label, Font::Bold, px, r.center().x, r.y + px * 0.33, w, Align::Center, c);
        }
        if alpha > 0.5 {
            self.hits.push(Hit { rect: r, act, thing: None });
        }
        r.x - px * 0.6
    }

    pub(super) fn outline(&mut self, sr: &R, radius: f64, t: &Thing) {
        if self.hovered(t) {
            let c = self.c(self.t.accent, 0.95);
            self.g.stroke(sr, radius, 1.6 * self.s, c);
        }
    }

    pub(super) fn rows(&mut self, rows: &[(&str, String)], r: R, px: f64, alpha: f64) {
        for (i, (k, v)) in rows.iter().enumerate() {
            let y = r.y + i as f64 * px * 1.9;
            if y + px * 1.5 > r.bottom() {
                break;
            }
            let c = self.c(self.t.muted, alpha);
            self.g.text(k, Font::Body, px, r.x, y, r.w * 0.45, Align::Left, c);
            let c = self.c(self.t.text, alpha);
            self.g.text(v, Font::Mono, px * 0.95, r.right(), y, r.w * 0.55, Align::Right, c);
        }
    }
}
