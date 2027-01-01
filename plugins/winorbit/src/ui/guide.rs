//! One screen that shows what fingers can do. It comes once, after the first touch at home, as nobody can guess a swipe.
use orbit_core::{R, V2};

use super::a;
use super::cards::Hit;
use super::hud::Action;
use super::map::Map;
use crate::sys::gfx::{Align, Font, Gfx};

#[derive(Clone, Copy, PartialEq)]
enum Sign {
    Tap,
    Swipe,
    Pinch,
    Hold,
    Home,
    Aside,
}

/// Height of a row, and of what is above and below them, in logical pixels.
const ROW: f64 = 50.0;
const HEAD: f64 = 60.0;
const FOOT: f64 = 74.0;

impl Map {
    /// What is true with the settings as they are.
    fn signs(&self) -> Vec<(Sign, &'static str, &'static str)> {
        let c = &self.cfg;
        let mut out = vec![
            (Sign::Tap, "Tap", "Opens it. Tap its title to go back out"),
            (Sign::Swipe, "Swipe", "Moves around"),
            (Sign::Pinch, "Pinch", "Closer and further away"),
            (Sign::Hold, "Hold", "Menu. Keep holding and move to carry it"),
        ];
        if c.home_handle {
            out.push((Sign::Home, "Tap the bar at the bottom", "Home, from any app. Pulling it up does the same"));
            out.push((Sign::Aside, "Push that bar sideways", "Previous app"));
        }
        out
    }

    pub(super) fn draw_guide(&mut self, g: &mut Gfx) {
        if !self.guide {
            return;
        }
        let (rows, t, vp) = (self.signs(), self.theme_now(), self.vp);
        let high = HEAD + rows.len() as f64 * ROW + FOOT;
        // All of it has to fit, also on a small screen held sideways.
        let s = self.ui().min((vp.h - 16.0) / high).min((vp.w - 16.0) / 400.0);
        let r = R::centered(vp.center(), (460.0 * s).min(vp.w - 16.0), high * s);
        g.fill(&vp, 0.0, a([0.0, 0.0, 0.0, 1.0], 0.55));
        self.hud_hits.push(Hit { rect: vp, act: Action::CloseGuide, thing: None });
        g.fill(&r, 18.0 * s, a(t.card_hi, 0.99));
        g.stroke(&r, 18.0 * s, s, a(t.border, 0.8));
        self.hud_hits.push(Hit { rect: r, act: Action::Nothing, thing: None });
        g.text("What your fingers can do", Font::Bold, 19.0 * s, r.x + 24.0 * s, r.y + 20.0 * s, r.w - 48.0 * s, Align::Left, t.text);
        for (i, (sign, title, what)) in rows.into_iter().enumerate() {
            let y = r.y + (HEAD + i as f64 * ROW) * s;
            let pad = R::new(r.x + 22.0 * s, y + 3.0 * s, 58.0 * s, 42.0 * s);
            g.fill(&pad, 9.0 * s, a(t.bg, 0.75));
            self.draw_sign(g, sign, &pad, s);
            let (x, w) = (pad.right() + 16.0 * s, r.right() - pad.right() - 32.0 * s);
            g.text(title, Font::Bold, 14.5 * s, x, y + 4.0 * s, w, Align::Left, t.text);
            g.text(what, Font::Body, 13.0 * s, x, y + 24.5 * s, w, Align::Left, t.text2);
        }
        let b = R::new(r.right() - 142.0 * s, r.bottom() - 58.0 * s, 120.0 * s, 42.0 * s);
        g.fill(&b, 21.0 * s, a(t.accent, if b.contains(self.pointer) { 1.0 } else { 0.94 }));
        g.text("Got it", Font::Bold, 15.0 * s, b.center().x, b.center().y - 10.2 * s, b.w, Align::Center, t.bg);
        self.hud_hits.push(Hit { rect: b, act: Action::CloseGuide, thing: None });
        let note = "Again: Options > Touch and mouse";
        g.text(note, Font::Body, 12.0 * s, r.x + 24.0 * s, b.center().y - 8.0 * s, b.x - r.x - 36.0 * s, Align::Left, t.muted);
    }

    /// A finger is a dot, and its way an arrow.
    fn draw_sign(&self, g: &mut Gfx, sign: Sign, r: &R, s: f64) {
        let (t, c) = (self.theme_now(), r.center());
        let at = |x: f64, y: f64| V2 { x: c.x + x * s, y: c.y + y * s };
        let (way, faint) = (a(t.accent, 0.9), a(t.muted, 0.9));
        let dot = |g: &mut Gfx, x: f64, y: f64| g.disc(at(x, y), 5.5 * s, t.accent);
        let arrow = |g: &mut Gfx, (x0, y0): (f64, f64), (x1, y1): (f64, f64)| {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let l = dx.hypot(dy);
            let (ux, uy) = (dx / l * 4.5, dy / l * 4.5);
            g.bar(at(x0, y0), at(x1, y1), 2.0 * s, way);
            g.bar(at(x1 - ux - uy, y1 - uy + ux), at(x1, y1), 2.0 * s, way);
            g.bar(at(x1 - ux + uy, y1 - uy - ux), at(x1, y1), 2.0 * s, way);
        };
        let ring = |g: &mut Gfx, d: f64| g.stroke(&R::centered(c, d * s, d * s), d * s / 2.0, 1.8 * s, way);
        match sign {
            Sign::Tap => {
                dot(g, 0.0, 0.0);
                ring(g, 22.0);
            }
            Sign::Swipe => {
                dot(g, -15.0, 0.0);
                arrow(g, (-7.0, 0.0), (18.0, 0.0));
            }
            Sign::Pinch => {
                dot(g, -6.5, 4.0);
                dot(g, 6.5, -4.0);
                arrow(g, (-15.0, 9.5), (-23.0, 14.5));
                arrow(g, (15.0, -9.5), (23.0, -14.5));
            }
            Sign::Hold => {
                dot(g, 0.0, 0.0);
                ring(g, 21.0);
                ring(g, 31.0);
            }
            Sign::Home => {
                g.bar(at(-16.0, 0.0), at(16.0, 0.0), 3.5 * s, faint);
                dot(g, 0.0, 0.0);
                ring(g, 20.0);
            }
            Sign::Aside => {
                g.bar(at(-14.0, 11.0), at(14.0, 11.0), 3.5 * s, faint);
                arrow(g, (-13.0, 0.0), (13.0, 0.0));
            }
        }
    }
}
