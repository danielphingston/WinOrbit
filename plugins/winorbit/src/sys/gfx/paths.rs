//! Path geometry: arcs and area charts.

use orbit_core::{Col, R, V2};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

use super::{col, pt, Gfx};

impl Gfx {
    /// Arc clockwise from `start` (radians, 0 = up) over `sweep`.
    /// Cached as a unit-radius geometry and positioned/scaled by the GPU transform.
    pub fn arc(&mut self, c: V2, r: f64, start: f64, sweep: f64, width: f64, color: Col) {
        let sweep = sweep.clamp(0.0, std::f64::consts::TAU - 0.003);
        if sweep < 0.002 || r < 1.0 || color[3] < 0.004 {
            return;
        }
        let key = ((start * 500.0).round() as i32, (sweep * 500.0).round() as i32);
        if !self.arcs.contains_key(&key) {
            if self.arcs.len() >= 64 {
                self.arcs.clear();
            }
            let (s0, sw) = (key.0 as f64 / 500.0, key.1 as f64 / 500.0);
            let at = |a: f64| pt(a.sin(), -a.cos());
            let seg = D2D1_ARC_SEGMENT {
                point: at(s0 + sw),
                size: D2D_SIZE_F { width: 1.0, height: 1.0 },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if sw > std::f64::consts::PI { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            };
            if let Some(g) = self.build_path(at(s0), false, |s| unsafe { s.AddArc(&seg) }) {
                self.arcs.insert(key, g);
            }
        }
        let Some(g) = self.arcs.get(&key) else { return };
        let rf = r as f32;
        unsafe {
            self.brush.SetColor(&col(color));
            self.dc.SetTransform(&Matrix3x2 { M11: rf, M12: 0.0, M21: 0.0, M22: rf, M31: c.x as f32, M32: c.y as f32 });
            self.dc.DrawGeometry(g, &self.brush, (width / r) as f32, &self.round_caps);
            self.dc.SetTransform(&Matrix3x2::identity());
        }
    }

    fn build_path(&self, start: D2D_POINT_2F, filled: bool, add: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry> {
        unsafe {
            let g = self.d2d.CreatePathGeometry().ok()?;
            let sink = g.Open().ok()?;
            sink.BeginFigure(start, if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            add(&sink);
            sink.EndFigure(if filled { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            sink.Close().ok()?;
            Some(g)
        }
    }

    fn path(&self, start: D2D_POINT_2F, filled: bool, add: impl FnOnce(&ID2D1GeometrySink), draw: impl FnOnce(&ID2D1PathGeometry)) {
        if let Some(g) = self.build_path(start, filled, add) {
            draw(&g);
        }
    }

    /// Area chart of values in 0..=1, newest at the right edge.
    pub fn chart(&self, r: &R, values: impl ExactSizeIterator<Item = f32>, cap: usize, c: Col) {
        let n = values.len();
        if n < 2 || r.w < 4.0 || c[3] < 0.004 {
            return;
        }
        let dx = r.w / (cap - 1) as f64;
        let x0 = r.right() - dx * (n - 1) as f64;
        let mut stack = [D2D_POINT_2F::default(); 128];
        let mut heap = Vec::new();
        let pts: &mut [D2D_POINT_2F] = if n <= stack.len() {
            &mut stack[..n]
        } else {
            heap.resize(n, D2D_POINT_2F::default());
            &mut heap[..]
        };
        for (i, v) in values.enumerate() {
            pts[i] = pt(x0 + dx * i as f64, r.bottom() - r.h * v.clamp(0.0, 1.0) as f64);
        }
        let area = [c[0], c[1], c[2], c[3] * 0.16];
        self.path(
            pt(x0, r.bottom()),
            true,
            |s| unsafe {
                s.AddLines(pts);
                s.AddLine(pt(r.right(), r.bottom()));
            },
            |g| unsafe { self.dc.FillGeometry(g, self.ink(area), None) },
        );
        self.path(pts[0], false, |s| unsafe { s.AddLines(&pts[1..]) }, |g| unsafe {
            self.dc.DrawGeometry(g, self.ink(c), (r.h as f32 * 0.02).clamp(1.0, 2.5), &self.round_caps)
        });
    }
}
