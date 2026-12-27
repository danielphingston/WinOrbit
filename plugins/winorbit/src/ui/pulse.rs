//! Home moving to the music: bars around the clock, and light in the wallpaper.
use std::f64::consts::PI;
use std::sync::Arc;

use orbit_core::config::{Colours, Visual};
use orbit_core::{smooth, Col, Theme, R, V2};

use super::assets::Assets;
use super::cards::Painter;
use crate::data::glow::PARTS;
use crate::data::loader::ImgSrc;
use crate::data::spectrum::{Spectrum, BANDS};
use crate::sys::gfx::Gfx;

/// The glow is soft anyway: one size for all screens.
const GLOW_PX: f64 = 1024.0;
/// Where the bars begin and how long they get, in radii of the clock.
const FROM: f64 = 1.035;
const LENGTH: f64 = 0.3;

type Tints = [Option<Col>; PARTS];

#[derive(Default)]
pub struct Pulse {
    pub now: Spectrum,
    /// The colours of this wallpaper.
    pub paper: Option<(Arc<str>, Tints)>,
    /// The colours of the cover, once there was one.
    pub cover: Tints,
}

impl Pulse {
    /// The colours of the ring from its low to its high end.
    fn ink(&self, how: Colours, t: &Theme) -> [Col; PARTS] {
        let own = [t.accent, t.accent2, t.accent3];
        let found = match how {
            Colours::Theme => [None; PARTS],
            Colours::Wallpaper => self.paper.as_ref().map_or([None; PARTS], |p| p.1),
            Colours::Cover => self.cover,
        };
        let any = found.iter().flatten().next().copied();
        std::array::from_fn(|i| found[i].or(any).unwrap_or(own[i]))
    }
}

fn blend(ink: &[Col; PARTS], at: f64) -> Col {
    let x = at.clamp(0.0, 1.0) * (PARTS - 1) as f64;
    let i = (x as usize).min(PARTS - 2);
    let k = (x - i as f64) as f32;
    std::array::from_fn(|c| ink[i][c] + (ink[i + 1][c] - ink[i][c]) * k)
}

/// How much larger the wallpaper is drawn on the bass.
pub fn swell(v: &Visual, now: &Spectrum) -> f64 {
    if v.effect.wallpaper() { 0.012 * v.strength.amount() * now.bass as f64 } else { 0.0 }
}

/// Adds light to the bright parts of the wallpaper in `r`. Each of its colours goes with other tones.
pub fn shine(g: &Gfx, assets: &mut Assets, path: &Arc<str>, r: &R, v: &Visual, now: &Spectrum, alpha: f64) {
    if !v.effect.wallpaper() || alpha < 0.01 {
        return;
    }
    let level = [now.bass.max(now.beat * 0.8), now.mid, now.high];
    for (i, l) in level.into_iter().enumerate() {
        // asked for also in silence, so that it is there with the first sound
        if let Some((img, fade)) = assets.image(&ImgSrc::Glow(path.clone(), i as u8), GLOW_PX) {
            g.draw_image(img, r, 0.0, (l as f64 * v.strength.amount() * alpha).min(1.0) as f32 * fade);
        }
    }
}

impl Painter<'_> {
    /// `sr` is the clock. The low tones are at the bottom, the high ones at the top, on both sides alike.
    pub fn ring(&mut self, sr: R, v: &Visual, pulse: &Pulse) {
        let (c, r) = (sr.center(), sr.w / 2.0);
        // up close the clock is a monitor of the system, and the bars would be off the screen
        let there = 1.0 - smooth(640.0, 1050.0, sr.w / self.s);
        if !v.effect.ring() || pulse.now.still() || there < 0.01 || !sr.scaled(1.4).intersects(&self.vp) {
            return;
        }
        let ink = pulse.ink(v.colours, &self.t);
        let amount = v.strength.amount();
        let light = self.c(ink[0], 0.2 * amount * there * pulse.now.bass as f64);
        self.g.glow(c, r * (1.5 + 0.1 * pulse.now.beat as f64), light);
        let wide = PI * r / BANDS as f64 * 0.42;
        for (i, b) in pulse.now.bands.iter().enumerate() {
            let b = *b as f64;
            if b < 0.01 {
                continue;
            }
            let at = (i as f64 + 0.5) / BANDS as f64;
            let ink = self.c(blend(&ink, at), there * smooth(0.0, 0.25, b) * (0.55 + 0.45 * b));
            let (from, to) = (r * FROM, r * (FROM + LENGTH * amount * b));
            let (s, k) = (PI * at).sin_cos();
            for side in [-1.0, 1.0] {
                let p = |r: f64| V2 { x: c.x + side * s * r, y: c.y + k * r };
                self.g.bar(p(from), p(to), wide, ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbit_core::config::{Effect, Strength};

    #[test]
    fn the_ring_has_the_colours_that_were_asked_for() {
        let t = crate::store::themes()[0].theme;
        let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
        let p = Pulse { paper: Some(("p".into(), [Some(red), None, Some(blue)])), ..Default::default() };
        assert_eq!(p.ink(Colours::Wallpaper, &t), [red, red, blue]);
        // no cover yet: those of the theme
        assert_eq!(p.ink(Colours::Cover, &t), [t.accent, t.accent2, t.accent3]);
        assert_eq!(blend(&[red, red, blue], 0.75), [0.5, 0.0, 0.5, 1.0]);
        assert_eq!((blend(&[red, red, blue], 0.0), blend(&[red, red, blue], 1.0)), (red, blue));
    }

    #[test]
    fn the_wallpaper_only_swells_a_little() {
        let loud = Spectrum { bass: 1.0, ..Default::default() };
        let v = |effect| Visual { effect, strength: Strength::Strong, ..Default::default() };
        assert!((0.005..0.02).contains(&swell(&v(Effect::Both), &loud)));
        assert_eq!((swell(&v(Effect::Ring), &loud), swell(&v(Effect::Both), &Spectrum::default())), (0.0, 0.0));
    }
}
