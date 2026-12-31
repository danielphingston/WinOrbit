//! A picture or a document in front of the user: how far it is zoomed in and which part of it is seen.
use crate::geom::{lerp, v2, R, V2};

/// Pulled past its edge it follows the finger this much.
const BAND: f64 = 0.35;

#[derive(Debug, Clone, Copy, Default)]
pub struct Stage {
    /// Where it is shown, and its size there without zoom.
    area: R,
    size: V2,
    /// Zoom as a logarithm: now, how fast it changes, and where it goes.
    lz: f64,
    v: f64,
    goal: f64,
    max: f64,
    /// The point on the screen that stays where it is while zooming.
    anchor: V2,
    /// Its middle, relative to the middle of the area.
    at: V2,
    glide: V2,
    held: bool,
}

impl Stage {
    /// Call before every frame: the area can grow, and the size is known once it has loaded.
    pub fn set(&mut self, area: R, size: V2, max: f64) {
        let fresh = self.size == V2::default();
        self.max = max.max(1.0).ln();
        if self.area == area && self.size == size {
            return;
        }
        (self.area, self.size) = (area, size);
        if fresh {
            self.reset();
        } else if self.goal <= 0.0 && self.size.y <= area.h {
            self.at = V2::default();
        }
    }

    /// As it is first seen: whole, or a long document from its beginning.
    pub fn reset(&mut self) {
        (self.lz, self.v, self.goal, self.glide, self.held) = (0.0, 0.0, 0.0, V2::default(), false);
        self.at = v2(0.0, ((self.size.y - self.area.h) / 2.0).max(0.0));
    }

    /// Forgets what it showed.
    pub fn clear(&mut self) {
        *self = Self { area: self.area, ..Self::default() };
    }

    pub fn zoom(&self) -> f64 {
        self.lz.exp()
    }

    /// Zoomed in, or on the way there.
    pub fn close(&self) -> bool {
        self.goal > 0.02
    }

    /// More of it above or below.
    pub fn long(&self) -> bool {
        self.limits(self.zoom()).y > 0.5
    }

    pub fn rect(&self) -> R {
        let c = self.area.center();
        R::centered(v2(c.x + self.at.x, c.y + self.at.y), self.size.x * self.zoom(), self.size.y * self.zoom())
    }

    fn limits(&self, z: f64) -> V2 {
        v2(((self.size.x * z - self.area.w) / 2.0).max(0.0), ((self.size.y * z - self.area.h) / 2.0).max(0.0))
    }

    fn within(&self, z: f64) -> V2 {
        let l = self.limits(z);
        v2(self.at.x.clamp(-l.x, l.x), self.at.y.clamp(-l.y, l.y))
    }

    /// Zooms by this factor around a point, in one smooth movement.
    pub fn zoom_by(&mut self, k: f64, at: V2) {
        self.goal = (self.goal + k.max(1e-3).ln()).clamp(0.0, self.max);
        (self.anchor, self.glide) = (at, V2::default());
    }

    /// Close to this point, or back out to all of it.
    pub fn toggle(&mut self, near: f64, at: V2) {
        self.goal = if self.close() { 0.0 } else { near.max(1.6).ln().min(self.max) };
        (self.anchor, self.glide) = (at, V2::default());
    }

    fn scale_around(&mut self, to: f64, p: V2) {
        let (c, k) = (self.area.center(), (to - self.lz).exp());
        let (x, y) = (p.x - c.x, p.y - c.y);
        self.at = v2(x + (self.at.x - x) * k, y + (self.at.y - y) * k);
        self.lz = to;
    }

    /// Two fingers hold it. It can be made a little smaller than it stays, see [`Self::small`].
    pub fn pinch(&mut self, k: f64, at: V2, by: V2) {
        let to = (self.lz + k.max(1e-3).ln()).clamp(-0.7, self.max + 0.3);
        self.scale_around(to, at);
        self.at = v2(self.at.x + by.x, self.at.y + by.y);
        (self.goal, self.v, self.anchor, self.held, self.glide) = (self.lz, 0.0, at, true, V2::default());
    }

    /// Pinched so far together that the user wants to get away from it.
    pub fn small(&self) -> bool {
        self.lz < -0.16
    }

    /// Moves it. Returns how far it was pulled past its left or right edge, which can lead to its neighbour.
    pub fn drag(&mut self, by: V2, dt: f64) -> f64 {
        self.held = true;
        let l = self.limits(self.zoom());
        let x = self.at.x + by.x;
        let past = x - x.clamp(-l.x, l.x);
        self.at.x = x - past;
        let y = self.at.y + by.y;
        let beyond = y.abs() > l.y && by.y * y > 0.0;
        self.at.y = if beyond { self.at.y + by.y * BAND } else { y };
        let k = 1.0 - (-dt / 0.04).exp();
        let dt = dt.max(1e-3);
        self.glide = v2(lerp(self.glide.x, by.x / dt, k), lerp(self.glide.y, by.y / dt, k));
        past
    }

    /// Lets go after it was held still for `rest` seconds.
    pub fn let_go(&mut self, rest: f64) {
        self.held = false;
        if rest > 0.08 {
            self.glide = V2::default();
        }
        self.goal = self.goal.clamp(0.0, self.max);
    }

    /// Glides up or down by this many pixels.
    pub fn scroll(&mut self, dy: f64) {
        // The distance covered until friction has stopped it.
        self.glide.y += dy * FRICTION;
    }

    /// Goes to a share of its height, 0 to 1.
    pub fn seek(&mut self, share: f64) {
        let l = self.limits(self.zoom()).y;
        (self.at.y, self.glide) = (lerp(l, -l, share.clamp(0.0, 1.0)), V2::default());
    }

    /// How much of its height is above the screen, 0 to 1, if there is more of it than fits.
    pub fn progress(&self) -> Option<f64> {
        let l = self.limits(self.zoom()).y;
        (l > 0.5).then(|| ((l - self.at.y) / (2.0 * l)).clamp(0.0, 1.0))
    }

    /// Returns true while it moves.
    pub fn step(&mut self, dt: f64) -> bool {
        if self.held {
            return true;
        }
        let mut moving = false;
        if (self.lz - self.goal).abs() > 1e-4 || self.v.abs() > 1e-3 {
            let mut s = crate::geom::Spring { x: self.lz, v: self.v };
            moving = s.settle(self.goal, 19.0, dt, 1e-4);
            self.v = s.v;
            self.scale_around(s.x, self.anchor);
        }
        if self.glide.x.hypot(self.glide.y) > 6.0 {
            self.at = v2(self.at.x + self.glide.x * dt, self.at.y + self.glide.y * dt);
            let k = (-FRICTION * dt).exp();
            self.glide = v2(self.glide.x * k, self.glide.y * k);
            moving = true;
        }
        let to = self.within(self.zoom());
        let off = to.dist(self.at);
        if off > 0.3 {
            // On its way out it is not held at the edge, or it would jump there.
            let k = 1.0 - (-dt * 16.0).exp();
            self.at = v2(lerp(self.at.x, to.x, k), lerp(self.at.y, to.y, k));
            if (to.x - self.at.x) * self.glide.x < 0.0 {
                self.glide.x = 0.0;
            }
            if (to.y - self.at.y) * self.glide.y < 0.0 {
                self.glide.y = 0.0;
            }
            moving = true;
        } else {
            self.at = to;
        }
        moving
    }
}

const FRICTION: f64 = 4.2;

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(w: f64, h: f64) -> Stage {
        let mut s = Stage::default();
        s.set(R::new(0.0, 0.0, 1000.0, 600.0), v2(w, h), 8.0);
        s
    }

    fn rest(s: &mut Stage) {
        for _ in 0..2000 {
            if !s.step(1.0 / 120.0) {
                return;
            }
        }
        panic!("never rests: {s:?}");
    }

    #[test]
    fn zooming_keeps_the_point_and_ends_within_the_picture() {
        let mut s = stage(900.0, 600.0);
        let p = v2(700.0, 200.0);
        let share = |s: &Stage| ((p.x - s.rect().x) / s.rect().w, (p.y - s.rect().y) / s.rect().h);
        let before = share(&s);
        s.toggle(3.0, p);
        for _ in 0..20 {
            s.step(0.01);
            let now = share(&s);
            assert!((now.0 - before.0).abs() < 0.02 && (now.1 - before.1).abs() < 0.02, "{now:?} {before:?}");
        }
        rest(&mut s);
        assert!((s.zoom() - 3.0).abs() < 0.01 && s.close());
        s.zoom_by(100.0, p);
        rest(&mut s);
        assert!((s.zoom() - 8.0).abs() < 0.01);
        s.toggle(3.0, p);
        rest(&mut s);
        assert_eq!((s.rect().center(), s.close()), (v2(500.0, 300.0), false));
    }

    #[test]
    fn a_flung_picture_stops_at_its_edge_and_hands_the_rest_on() {
        let mut s = stage(1000.0, 600.0);
        s.toggle(2.0, v2(500.0, 300.0));
        rest(&mut s);
        assert_eq!(s.drag(v2(200.0, 0.0), 0.01), 0.0);
        assert!((s.drag(v2(400.0, 0.0), 0.01) - 100.0).abs() < 1e-6);
        s.let_go(0.0);
        rest(&mut s);
        assert!((s.rect().x).abs() < 0.5);
    }

    #[test]
    fn a_long_document_starts_at_its_top_and_scrolls_to_its_end() {
        let mut s = stage(500.0, 6000.0);
        assert!((s.rect().y).abs() < 1e-6 && s.long() && !s.close());
        assert_eq!(s.progress(), Some(0.0));
        s.scroll(-300.0);
        rest(&mut s);
        assert!((s.rect().y + 300.0).abs() < 15.0, "{}", s.rect().y);
        s.scroll(-99999.0);
        rest(&mut s);
        assert!((s.rect().bottom() - 600.0).abs() < 0.5 && s.progress() == Some(1.0));
        s.seek(0.5);
        assert!((s.progress().unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(stage(500.0, 600.0).progress(), None);
    }

    #[test]
    fn pinching_together_asks_to_leave_and_otherwise_comes_back() {
        let mut s = stage(800.0, 600.0);
        s.pinch(0.9, v2(500.0, 300.0), v2(0.0, 0.0));
        assert!(!s.small());
        s.pinch(0.8, v2(500.0, 300.0), v2(10.0, 0.0));
        assert!(s.small() && s.step(0.01));
        s.let_go(0.0);
        rest(&mut s);
        assert!((s.zoom() - 1.0).abs() < 1e-3 && s.rect().center().dist(v2(500.0, 300.0)) < 0.5);
    }

    #[test]
    fn a_larger_area_keeps_it_in_the_middle() {
        let mut s = stage(900.0, 600.0);
        s.set(R::new(0.0, 0.0, 1000.0, 800.0), v2(1000.0, 667.0), 8.0);
        assert_eq!(s.rect().center(), v2(500.0, 400.0));
    }
}
