//! Path geometry: arcs and area charts.

use orbit_core::{Col, R, V2};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

use super::{pt, Gfx};

impl Gfx {
    /// Arc clockwise from `start` (radians, 0 = up) over `sweep`.
    pub fn arc(&self, c: V2, r: f64, start: f64, sweep: f64, width: f64, color: Col) {
        let sweep = sweep.clamp(0.0, std::f64::consts::TAU - 0.003);
        if sweep < 0.002 || r < 1.0 || color[3] < 0.004 {
            return;
        }
        let at = |a: f64| pt(c.x + r * a.sin(), c.y - r * a.cos());
        let seg = D2D1_ARC_SEGMENT {
            point: at(start + sweep),
            size: D2D_SIZE_F { width: r as f32, height: r as f32 },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if sweep > std::f64::consts::PI { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
        };
        self.path(at(start), false, |s| unsafe { s.AddArc(&seg) }, |g| unsafe {
            self.dc.DrawGeometry(g, self.ink(color), width as f32, &self.round_caps)
        });
    }

    fn path(&self, start: D2D_POINT_2F, filled: bool, add: impl FnOnce(&ID2D1GeometrySink), draw: impl FnOnce(&ID2D1PathGeometry)) {
        unsafe {
            let Ok(g) = self.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = g.Open() else { return };
            sink.BeginFigure(start, if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            add(&sink);
            sink.EndFigure(if filled { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            if sink.Close().is_ok() {
                draw(&g);
            }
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
        let pts: Vec<D2D_POINT_2F> = values
            .enumerate()
            .map(|(i, v)| pt(x0 + dx * i as f64, r.bottom() - r.h * v.clamp(0.0, 1.0) as f64))
            .collect();
        let area = [c[0], c[1], c[2], c[3] * 0.16];
        self.path(
            pt(x0, r.bottom()),
            true,
            |s| unsafe {
                s.AddLines(&pts);
                s.AddLine(pt(r.right(), r.bottom()));
            },
            |g| unsafe { self.dc.FillGeometry(g, self.ink(area), None) },
        );
        self.path(pts[0], false, |s| unsafe { s.AddLines(&pts[1..]) }, |g| unsafe {
            self.dc.DrawGeometry(g, self.ink(c), (r.h as f32 * 0.02).clamp(1.0, 2.5), &self.round_caps)
        });
    }
}
