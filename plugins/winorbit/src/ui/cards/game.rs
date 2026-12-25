//! The card of a game: its cover, then artwork and details.
use orbit_core::{lerp, smooth, R};

use super::Painter;
use crate::data::loader::ImgSrc;
use crate::data::steam::Game;
use crate::sys::gfx::{Align, Font};
use crate::ui::hud::Action;
use crate::ui::world::Spec;
use crate::ui::{ago, bytes};

impl Painter<'_> {
    // ---- games ------------------------------------------------------------------------

    pub(super) fn game(&mut self, sr: R, spec: &Spec, game: &Game) {
        let w = sr.w / self.s;
        let radius = (sr.w * 0.05).min(12.0 * self.s);
        let c = self.c(self.t.card_hi, 1.0);
        self.g.fill(&sr, radius, c);
        let info = smooth(185.0, 270.0, w);
        // Close up, the cover gives way to the wide artwork with the details below it.
        let deep = smooth(420.0, 640.0, w);
        let cover = spec.icon.as_ref().and_then(|i| self.assets.image(i, sr.h));
        let missing = cover.is_none();
        if let Some((img, fade)) = cover {
            // Games that would have to be downloaded first stand back a little.
            let here = if game.installed() || self.hover == Some(&spec.thing) { 1.0 } else { 0.62 };
            self.g.draw_image(img, &sr, radius, fade * ((1.0 - 0.8 * deep) * here * self.alpha) as f32);
        }
        if missing || deep > 0.0 {
            let k = if missing { 1.0 } else { 0.0 };
            let px = (sr.w * 0.11).min(26.0 * self.s);
            let c = self.c(self.t.text, k * (1.0 - info));
            self.g.text(&game.name, Font::Bold, px, sr.center().x, sr.center().y - px, sr.w * 0.9, Align::Center, c);
        }
        if info > 0.01 {
            let ph = sr.h * lerp(0.26, 0.56, deep);
            // Reaches under the artwork's rounded corners.
            let panel = R::new(sr.x, sr.bottom() - ph - radius * deep, sr.w, ph + radius * deep);
            let c = self.c(self.t.bg, info * lerp(0.86, 0.94, deep));
            self.g.fill(&panel, radius, c);
            if deep > 0.01 {
                let hero = R::new(sr.x, sr.y, sr.w, sr.h - ph);
                if let Some(h) = &game.hero {
                    if let Some((img, fade)) = self.assets.image(&ImgSrc::File(h.clone()), hero.w) {
                        self.g.draw_image(img, &hero, radius, fade * (deep * self.alpha) as f32);
                    }
                }
            }
            let px = (sr.w * 0.075).min(24.0 * self.s);
            let (x, mut y) = (sr.x + sr.w * 0.06, panel.bottom() - ph + ph.min(sr.h * 0.3) * 0.12);
            let tw = sr.w * 0.88;
            let c = self.c(self.t.text, info);
            self.g.text(&game.name, Font::Bold, px, x, y, tw, Align::Left, c);
            y += px * 1.5;
            let c = self.c(self.t.text2, info * (1.0 - deep));
            self.g.text(&spec.sub, Font::Body, px * 0.72, x, y, tw, Align::Left, c);
            if deep > 0.01 {
                let last = if game.last_played > 0 { ago(self.unix, game.last_played) } else { "never".into() };
                let mut rows = vec![
                    ("Last session", last),
                    ("On disk", if game.bytes > 0 { bytes(game.bytes) } else if game.shortcut { "added by you".into() } else { "not installed".into() }),
                    ("Steam app", game.id.to_string()),
                ];
                if game.minutes > 0 {
                    rows.insert(0, ("Played", format!("{:.1} hours", game.minutes as f64 / 60.0)));
                }
                self.rows(&rows, R::new(x, y, tw, panel.bottom() - y), px * 0.72, deep);
            }
            self.button(if game.installed() { "Play" } else { "Install" }, sr.right() - sr.w * 0.06, sr.bottom() - px * 2.4, px * 0.75, smooth(270.0, 340.0, w), Action::Open(spec.thing.clone()));
        }
        self.outline(&sr, radius, &spec.thing);
    }
}
