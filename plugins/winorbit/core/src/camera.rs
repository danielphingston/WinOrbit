use crate::config::{Feel, Motion};
use crate::geom::*;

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


#[derive(Debug, Clone)]
struct Path {
    rho: f64,
    c0: V2,
    dir: V2,
    w0: f64,
    dist: f64,
    r0: f64,
    len: f64,
    /// ln(w1/w0) sign for the pure-zoom special case.
    pure_zoom: Option<f64>,
}

impl Path {
    fn new(rho: f64, c0: V2, w0: f64, c1: V2, w1: f64) -> Path {
        let dist = c0.dist(c1);
        if dist < 1e-6 * w0.min(w1) {
            let l = (w1 / w0).ln();
            return Path { rho, c0, dir: v2(0.0, 0.0), w0, dist: 0.0, r0: 0.0, len: l.abs() / rho, pure_zoom: Some(l.signum()) };
        }
        let r2 = rho * rho;
        let b0 = (w1 * w1 - w0 * w0 + r2 * r2 * dist * dist) / (2.0 * w0 * r2 * dist);
        let b1 = (w1 * w1 - w0 * w0 - r2 * r2 * dist * dist) / (2.0 * w1 * r2 * dist);
        // ln(-b + sqrt(b²+1)) == -asinh(b), without the cancellation for large b.
        let (r0, r1) = (-b0.asinh(), -b1.asinh());
        let dir = v2((c1.x - c0.x) / dist, (c1.y - c0.y) / dist);
        Path { rho, c0, dir, w0, dist, r0, len: (r1 - r0) / rho, pure_zoom: None }
    }

    /// Centre and visible width at fraction `f` of the path.
    fn at(&self, f: f64) -> (V2, f64) {
        let (s, rho) = (f * self.len, self.rho);
        if let Some(sign) = self.pure_zoom {
            return (self.c0, self.w0 * (sign * rho * s).exp());
        }
        let a = rho * s + self.r0;
        let u = self.w0 / (rho * rho) * (self.r0.cosh() * a.tanh() - self.r0.sinh());
        let u = u.clamp(0.0, self.dist);
        let w = self.w0 * self.r0.cosh() / a.cosh();
        (v2(self.c0.x + self.dir.x * u, self.c0.y + self.dir.y * u), w)
    }
}

impl Camera {
    pub fn new(vp: V2) -> Self {
        Self {
            c: v2(0.0, 0.0),
            lz: 0.0,
            vp,
            vz: 0.0,
            target_lz: 0.0,
            anchor: v2(vp.x / 2.0, vp.y / 2.0),
            glide: v2(0.0, 0.0),
            dragging: false,
            homing: false,
            flight: None,
            home: (v2(0.0, 0.0), 0.0),
            bounds: R::default(),
            max_lz: 30.0,
            feel: Motion::default().feel(1.0),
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
            // Zooming out is pulled to the home framing on the way, so it always lands centred.
            // Otherwise the centre is only kept inside the world.
            let reach = if self.homing { 0.8 } else { 0.12 };
            let pull = 1.0 - smooth(self.home.1, self.home.1 + reach, self.lz);
            let b = self.bounds;
            let inside = v2(self.c.x.clamp(b.x, b.right()), self.c.y.clamp(b.y, b.bottom()));
            let goal = v2(lerp(inside.x, self.home.0.x, pull), lerp(inside.y, self.home.0.y, pull));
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
}
