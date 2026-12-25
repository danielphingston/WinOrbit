/// World coordinates are f64 so that nested folders can be zoomed into many levels deep
/// without losing sub-pixel precision.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

pub const fn v2(x: f64, y: f64) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn dist(self, o: V2) -> f64 {
        (self.x - o.x).hypot(self.y - o.y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct R {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl R {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> R {
        R { x, y, w, h }
    }
    pub fn centered(c: V2, w: f64, h: f64) -> R {
        R::new(c.x - w / 2.0, c.y - h / 2.0, w, h)
    }
    pub fn center(&self) -> V2 {
        v2(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn contains(&self, p: V2) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    pub fn intersects(&self, o: &R) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn inset(&self, d: f64) -> R {
        R::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }
    /// Scale around the centre.
    pub fn scaled(&self, k: f64) -> R {
        R::centered(self.center(), self.w * k, self.h * k)
    }
    pub fn lerp(&self, o: &R, t: f64) -> R {
        R::new(
            lerp(self.x, o.x, t),
            lerp(self.y, o.y, t),
            lerp(self.w, o.w, t),
            lerp(self.h, o.h, t),
        )
    }
    /// Largest rect of `aspect` (w/h) centred inside self.
    pub fn fit(&self, aspect: f64) -> R {
        let w = self.w.min(self.h * aspect);
        R::centered(self.center(), w, w / aspect)
    }
}

pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Hermite ramp from 0 at `a` to 1 at `b`.
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn ease_in_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Critically damped spring, integrated exactly, so motion is identical at 60 and 165 Hz.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spring {
    pub x: f64,
    pub v: f64,
}

impl Spring {
    pub fn at(x: f64) -> Self {
        Self { x, v: 0.0 }
    }
    pub fn step(&mut self, target: f64, omega: f64, dt: f64) {
        let d = self.x - target;
        let c = self.v + omega * d;
        let e = (-omega * dt).exp();
        self.x = target + (d + c * dt) * e;
        self.v = (self.v - omega * c * dt) * e;
    }
    /// Steps and snaps once both error and velocity are below `eps`. Returns true while moving.
    pub fn settle(&mut self, target: f64, omega: f64, dt: f64, eps: f64) -> bool {
        if self.x == target && self.v == 0.0 {
            return false;
        }
        self.step(target, omega, dt);
        if (self.x - target).abs() < eps && self.v.abs() < eps * omega {
            *self = Self::at(target);
            return false;
        }
        true
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SpringRect([Spring; 4]);

impl SpringRect {
    pub fn at(r: R) -> Self {
        Self([r.x, r.y, r.w, r.h].map(Spring::at))
    }
    pub fn get(&self) -> R {
        let [x, y, w, h] = self.0.map(|s| s.x);
        R::new(x, y, w, h)
    }
    pub fn settle(&mut self, t: R, omega: f64, dt: f64) -> bool {
        let mut moving = false;
        for (s, t) in self.0.iter_mut().zip([t.x, t.y, t.w, t.h]) {
            moving |= s.settle(t, omega, dt, 0.02);
        }
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_is_frame_rate_independent() {
        let run = |hz: usize| {
            let mut s = Spring::at(0.0);
            for _ in 0..hz / 5 {
                s.step(1.0, 14.0, 1.0 / hz as f64);
            }
            s.x
        };
        assert!((run(60) - run(240)).abs() < 1e-9);
    }

    #[test]
    fn spring_never_overshoots_from_rest() {
        let mut s = Spring::at(0.0);
        for _ in 0..500 {
            s.step(1.0, 14.0, 0.006);
            assert!(s.x <= 1.0 + 1e-12);
        }
    }
}
