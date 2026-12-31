//! The map's camera: zoom, pan and flights.
mod path;

use crate::config::{Feel, Motion};
use crate::geom::*;
use path::Path;

/// Zoom/pan camera. `lz` is ln(pixels per world unit).
///
/// Two kinds of motion, both continuous and interruptible:
/// * free: wheel zoom springs in log space while the world point under the cursor stays
///   exactly under the cursor on every frame; drags end in an inertial glide.
/// * flight: the van Wijk & Nuij optimal zoom/pan path, which backs out, travels and dives
///   in with constant perceived speed instead of sliding across the map at high zoom.
#[derive(Debug, Clone)]
pub struct Camera {
    pub c: V2,
    pub lz: f64,
    pub vp: V2,
    vz: f64,
    target_lz: f64,
    anchor: V2,
    glide: V2,
    dragging: bool,
    /// The user is zooming out, so the view is drawn towards its home framing.
    homing: bool,
    flight: Option<Flight>,
    home: (V2, f64),
    bounds: R,
    wings: (bool, bool),
    pub max_lz: f64,
    pub feel: Feel,
}

#[derive(Debug, Clone)]
struct Flight {
    path: Path,
    to: (V2, f64),
    t: f64,
    dur: f64,
    ease_out_only: bool,
}

impl Camera {
    pub fn new(vp: V2) -> Self {
        Self {
            c: v2(0.0, 0.0), lz: 0.0, vp, vz: 0.0, target_lz: 0.0,
            anchor: v2(vp.x / 2.0, vp.y / 2.0), glide: v2(0.0, 0.0),
            dragging: false, homing: false, flight: None,
            home: (v2(0.0, 0.0), 0.0), bounds: R::default(), wings: (false, false),
            max_lz: 30.0, feel: Motion::default().feel(1.0),
        }
    }

    pub fn zoom(&self) -> f64 {
        self.lz.exp()
    }

    pub fn to_screen(&self, r: R) -> R {
        let z = self.zoom();
        R::new(
            (r.x - self.c.x) * z + self.vp.x / 2.0,
            (r.y - self.c.y) * z + self.vp.y / 2.0,
            r.w * z,
            r.h * z,
        )
    }

    pub fn to_world(&self, r: R) -> R {
        let z = self.zoom();
        let o = self.point_to_world(v2(r.x, r.y));
        R::new(o.x, o.y, r.w / z, r.h / z)
    }

    pub fn point_to_world(&self, p: V2) -> V2 {
        let z = self.zoom();
        v2((p.x - self.vp.x / 2.0) / z + self.c.x, (p.y - self.vp.y / 2.0) / z + self.c.y)
    }

    /// Defines the fully zoomed out framing.
    pub fn set_world(&mut self, world: R) {
        self.bounds = world;
        self.home = self.framing(world, 1.0);
    }

    /// Panning into empty sides reverts to center; populated wings stay where you panned.
    pub fn set_wings(&mut self, left: bool, right: bool) { self.wings = (left, right); }

    /// Home-zoom camera centered on the left or right off-screen wing page.
    pub fn wing(&self, left: bool) -> (V2, f64) {
        (v2(self.home.0.x + if left { -self.bounds.w } else { self.bounds.w }, self.home.0.y), self.home.1)
    }

    pub fn home(&self) -> (V2, f64) {
        self.home
    }

    pub fn home_lz(&self) -> f64 {
        self.home.1
    }

    /// Camera that shows `r` filling `fill` of the viewport.
    pub fn framing(&self, r: R, fill: f64) -> (V2, f64) {
        let z = (self.vp.x / r.w.max(1e-12)).min(self.vp.y / r.h.max(1e-12)) * fill;
        (r.center(), z.ln())
    }

    /// Camera for which world rect `r` lands exactly on screen rect `s`.
    pub fn aligning(&self, r: R, s: R) -> (V2, f64) {
        let z = s.w / r.w.max(1e-12);
        let (rc, sc) = (r.center(), s.center());
        (
            v2(rc.x - (sc.x - self.vp.x / 2.0) / z, rc.y - (sc.y - self.vp.y / 2.0) / z),
            z.ln(),
        )
    }

    pub fn jump(&mut self, (c, lz): (V2, f64)) {
        self.c = c;
        self.stop();
        self.lz = lz;
        self.target_lz = lz;
    }

    fn stop(&mut self) {
        self.flight = None;
        self.homing = false;
        self.vz = 0.0;
        self.target_lz = self.lz;
        self.glide = v2(0.0, 0.0);
    }

    pub fn fly(&mut self, to: (V2, f64)) {
        self.fly_scaled(to, 1.0);
    }

    pub fn fly_home(&mut self) {
        self.fly(self.home);
    }

    pub fn fly_scaled(&mut self, to: (V2, f64), speed: f64) {
        // Already heading there: do not restart the easing.
        if let Some(f) = &self.flight {
            if f.to.0.dist(to.0) * to.1.exp() < 0.5 && (f.to.1 - to.1).abs() < 1e-3 {
                return;
            }
        }
        let moving = self.flight.is_some() || self.vz.abs() > 0.2;
        self.stop();
        let w = |lz: f64| self.vp.x / lz.exp();
        let path = Path::new(self.feel.swoop, self.c, w(self.lz), to.0, w(to.1));
        if path.len < 1e-4 || self.feel.flight.is_infinite() {
            return self.jump(to);
        }
        let dur = (0.24 + 0.17 * path.len).min(0.85) / (speed * self.feel.flight);
        self.flight = Some(Flight { path, to, t: 0.0, dur, ease_out_only: moving });
    }

    pub fn in_flight(&self) -> bool {
        self.flight.is_some()
    }

    /// Where the camera is or will be once the current flight lands.
    pub fn destination(&self) -> (V2, f64) {
        self.flight.as_ref().map_or((self.c, self.lz), |f| f.to)
    }

    /// 0..1 through the current flight, 1 when not flying.
    pub fn progress(&self) -> f64 {
        self.flight.as_ref().map_or(1.0, |f| f.t / f.dur)
    }

    pub fn wheel(&mut self, dlz: f64, at: V2) {
        if self.flight.is_some() {
            self.stop();
        }
        self.anchor = at;
        self.homing = dlz < 0.0;
        self.glide = v2(0.0, 0.0);
        self.target_lz = (self.target_lz + dlz).clamp(self.home.1 - 0.22, self.max_lz.max(self.home.1));
    }

    pub fn drag(&mut self, dx: f64, dy: f64, dt: f64) {
        if self.flight.is_some() {
            self.stop();
        }
        self.dragging = true;
        self.homing = false;
        let z = self.zoom();
        self.c.x -= dx / z;
        self.c.y -= dy / z;
        let k = 1.0 - (-dt / 0.04).exp();
        let dt = dt.max(1e-3);
        self.glide.x = lerp(self.glide.x, dx / dt, k);
        self.glide.y = lerp(self.glide.y, dy / dt, k);
    }

    pub fn end_drag(&mut self, idle: f64) {
        self.dragging = false;
        if idle > 0.06 {
            self.glide = v2(0.0, 0.0);
        }
    }

    /// Simultaneous 1:1 pinch-to-zoom and pan anchored at the midpoint between two fingers.
    pub fn pinch(&mut self, dlz: f64, dx: f64, dy: f64, anchor: V2) {
        if self.flight.is_some() {
            self.stop();
        }
        self.dragging = true;
        self.homing = dlz < 0.0;
        self.glide = v2(0.0, 0.0);
        let held = self.point_to_world(anchor);
        self.lz = (self.lz + dlz).clamp(self.home.1 - 0.25, self.max_lz.max(self.home.1));
        self.target_lz = self.lz;
        self.vz = 0.0;
        let now = self.point_to_world(anchor);
        let z = self.zoom();
        self.c.x += held.x - now.x - dx / z;
        self.c.y += held.y - now.y - dy / z;
    }

    /// Advances the camera. Returns true while something is still moving.
    pub fn step(&mut self, dt: f64) -> bool {
        if let Some(f) = &mut self.flight {
            f.t += dt;
            let t = f.t / f.dur;
            if t >= 1.0 {
                let to = f.to;
                self.jump(to);
                return true;
            }
            let e = if f.ease_out_only { 1.0 - (1.0 - t).powi(3) } else { ease_in_out(t) };
            let (c, w) = f.path.at(e);
            self.c = c;
            self.lz = (self.vp.x / w).ln();
            self.target_lz = self.lz;
            return true;
        }

        let mut moving = false;
        // Elastic lower limit.
        if self.target_lz < self.home.1 {
            self.target_lz += (self.home.1 - self.target_lz) * (1.0 - (-9.0 * dt).exp());
            if self.home.1 - self.target_lz < 1e-3 {
                self.target_lz = self.home.1;
            }
            moving = true;
        }
        if self.lz != self.target_lz || self.vz != 0.0 {
            let held = self.point_to_world(self.anchor);
            let mut s = Spring { x: self.lz, v: self.vz };
            moving |= s.settle(self.target_lz, self.feel.zoom, dt, 2e-4);
            (self.lz, self.vz) = (s.x, s.v);
            let now = self.point_to_world(self.anchor);
            self.c.x += held.x - now.x;
            self.c.y += held.y - now.y;
        }
        let z = self.zoom();
        if !self.dragging {
            if self.glide.x.hypot(self.glide.y) > 8.0 {
                self.c.x -= self.glide.x * dt / z;
                self.c.y -= self.glide.y * dt / z;
                let k = (-4.5 * dt).exp();
                self.glide = v2(self.glide.x * k, self.glide.y * k);
                moving = true;
            }
            // Panning into an empty side snaps back to center; populated wings stay where you panned.
            let reach = if self.homing { 0.8 } else { 0.12 };
            let pull = 1.0 - smooth(self.home.1, self.home.1 + reach, self.lz);
            let pw = self.bounds.w;
            let (l, r) = (self.wings.0 as u8 as f64 * pw, self.wings.1 as u8 as f64 * pw);
            let b = R::new(self.bounds.x - l, self.bounds.y, self.bounds.w + l + r, self.bounds.h);
            let inside = v2(self.c.x.clamp(b.x, b.right()), self.c.y.clamp(b.y, b.bottom()));
            let rest_x = self.c.x.clamp(self.home.0.x - l, self.home.0.x + r);
            let goal = v2(lerp(inside.x, rest_x, pull), lerp(inside.y, self.home.0.y, pull));
            if goal.dist(self.c) * z > 0.25 {
                let k = 1.0 - (-7.0 * dt).exp();
                self.c.x += (goal.x - self.c.x) * k;
                self.c.y += (goal.y - self.c.y) * k;
                moving = true;
            }
        }
        moving || self.dragging
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> Camera {
        let mut c = Camera::new(v2(1600.0, 900.0));
        c.set_world(R::new(-800.0, -450.0, 1600.0, 900.0));
        c.jump(c.home);
        c
    }

    #[test]
    fn wheel_keeps_the_point_under_the_cursor_on_every_frame() {
        let mut c = cam();
        c.jump((v2(100.0, 50.0), 3.0));
        let at = v2(1234.0, 210.0);
        let before = c.point_to_world(at);
        c.wheel(1.5, at);
        for _ in 0..40 {
            c.step(1.0 / 165.0);
            let now = c.point_to_world(at);
            assert!(now.dist(before) * c.zoom() < 0.01, "drifted {}", now.dist(before));
        }
    }

    #[test]
    fn flight_is_continuous_and_lands_exactly() {
        let mut c = cam();
        let to = c.framing(R::new(500.0, 300.0, 4.0, 3.0), 0.9);
        c.fly(to);
        let mut last = (c.c, c.lz);
        let mut n = 0;
        while c.in_flight() {
            c.step(1.0 / 165.0);
            assert!((c.lz - last.1).abs() < 0.25, "zoom jumped by {}", c.lz - last.1);
            assert!(c.c.dist(last.0) * c.zoom() < 400.0, "pan jumped");
            last = (c.c, c.lz);
            n += 1;
        }
        assert!(n > 30);
        assert!((c.lz - to.1).abs() < 1e-9 && c.c.dist(to.0) < 1e-9);
    }

    #[test]
    fn motion_off_arrives_at_once_and_calm_backs_out_less() {
        let to = |c: &Camera| c.framing(R::new(500.0, 300.0, 40.0, 30.0), 0.9);
        let mut c = cam();
        c.feel = Motion::Off.feel(1.0);
        c.fly(to(&c));
        assert!(!c.in_flight() && c.lz == to(&c).1);
        let widest = |m: Motion| {
            let mut c = cam();
            c.jump(c.framing(R::new(-500.0, 0.0, 40.0, 30.0), 0.9));
            c.feel = m.feel(1.0);
            c.fly(to(&c));
            let mut low = f64::MAX;
            while c.in_flight() {
                c.step(0.005);
                low = low.min(c.lz);
            }
            low
        };
        assert!(widest(Motion::Calm) > widest(Motion::Smooth));
    }

    #[test]
    fn extreme_flights_stay_finite() {
        let mut c = cam();
        c.fly(c.framing(R::new(1.0, 1.0, 1e-7, 1e-7), 1.0));
        while c.in_flight() {
            c.step(0.01);
            assert!(c.lz.is_finite() && c.c.x.is_finite());
        }
        c.fly_home();
        while c.in_flight() {
            c.step(0.01);
            assert!(c.lz.is_finite() && c.c.x.is_finite());
        }
    }

    #[test]
    fn aligning_maps_world_rect_to_screen_rect() {
        let mut c = cam();
        let (w, s) = (R::new(10.0, 20.0, 160.0, 90.0), R::new(200.0, 100.0, 800.0, 450.0));
        c.jump(c.aligning(w, s));
        let got = c.to_screen(w);
        assert!((got.x - s.x).abs() < 1e-6 && (got.bottom() - s.bottom()).abs() < 1e-6);
    }

    #[test]
    fn a_flight_stays_where_it_landed() {
        let mut c = cam();
        let to = c.framing(R::new(300.0, -400.0, 500.0, 300.0), 0.9);
        c.fly(to);
        for _ in 0..1000 {
            c.step(0.006);
        }
        assert!(c.c.dist(to.0) < 1e-9);
    }

    #[test]
    fn zooming_out_always_returns_to_home() {
        let mut c = cam();
        c.jump((v2(700.0, 400.0), 4.0));
        c.wheel(-20.0, v2(10.0, 10.0));
        for _ in 0..2000 {
            if !c.step(0.006) {
                break;
            }
        }
        assert!((c.lz - c.home.1).abs() < 1e-3 && c.c.dist(c.home.0) < 1.0);
    }

    #[test]
    fn pinch_keeps_anchor_locked_and_clamps_to_bounds() {
        let mut c = cam();
        c.jump((v2(80.0, -40.0), 1.0));
        let anchor = v2(900.0, 420.0);
        let before = c.point_to_world(anchor);
        c.pinch(0.6, 0.0, 0.0, anchor);
        let after = c.point_to_world(anchor);
        assert!(after.dist(before) * c.zoom() < 1e-6);
        c.pinch(-10.0, 0.0, 0.0, anchor);
        assert!(c.lz >= c.home.1 - 0.26);
    }

    #[test]
    fn populated_wing_stays_when_panned_and_empty_wing_reverts_to_center() {
        let mut c = cam();
        c.set_wings(true, false);
        // Panning left into the populated Left wing stays there.
        c.drag(1200.0, 0.0, 0.1);
        c.end_drag(0.1);
        for _ in 0..500 { c.step(0.01); }
        assert!(c.c.x < -1000.0, "left wing should stay panned, got {}", c.c.x);
        // Panning right into the empty Right wing reverts back to Home center.
        c.jump(c.home);
        c.drag(-900.0, 0.0, 0.1);
        c.end_drag(0.1);
        for _ in 0..800 { c.step(0.01); }
        assert!(c.c.x.abs() < 2.0, "empty right side should revert to center, got {}", c.c.x);
    }
}
