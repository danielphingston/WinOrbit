//! The van Wijk & Nuij zoom/pan path that flights follow.

use crate::geom::*;

#[derive(Debug, Clone)]
pub(super) struct Path {
    rho: f64,
    c0: V2,
    dir: V2,
    w0: f64,
    dist: f64,
    r0: f64,
    pub(super) len: f64,
    /// ln(w1/w0) sign for the pure-zoom special case.
    pure_zoom: Option<f64>,
}

impl Path {
    pub(super) fn new(rho: f64, c0: V2, w0: f64, c1: V2, w1: f64) -> Path {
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
    pub(super) fn at(&self, f: f64) -> (V2, f64) {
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
