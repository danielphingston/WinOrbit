//! Drawing helpers: fills, outlines, lines, light and clipping.

use orbit_core::{Col, R, V2};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

use super::{col, pt, rect, Gfx};

impl Gfx {
    // ---- primitives -------------------------------------------------------------------

    pub(super) fn ink(&self, c: Col) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&col(c)) };
        &self.brush
    }

    pub fn fill(&self, r: &R, radius: f64, c: Col) {
        if c[3] < 0.004 {
            return;
        }
        unsafe {
            // Rounded corners below half a pixel are invisible but cost a tessellation.
            if radius < 0.6 {
                self.dc.FillRectangle(&rect(r), self.ink(c));
            } else {
                let rr = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius as f32, radiusY: radius as f32 };
                self.dc.FillRoundedRectangle(&rr, self.ink(c));
            }
        }
    }

    pub fn stroke(&self, r: &R, radius: f64, width: f64, c: Col) {
        if c[3] < 0.004 {
            return;
        }
        let rr = D2D1_ROUNDED_RECT { rect: rect(&r.inset(width / 2.0)), radiusX: radius as f32, radiusY: radius as f32 };
        unsafe { self.dc.DrawRoundedRectangle(&rr, self.ink(c), width as f32, None) }
    }

    pub fn line(&self, a: V2, b: V2, width: f64, c: Col) {
        if c[3] >= 0.004 {
            unsafe { self.dc.DrawLine(pt(a.x, a.y), pt(b.x, b.y), self.ink(c), width as f32, None) }
        }
    }

    /// A line with round ends.
    pub fn bar(&self, a: V2, b: V2, width: f64, c: Col) {
        if c[3] >= 0.004 {
            unsafe { self.dc.DrawLine(pt(a.x, a.y), pt(b.x, b.y), self.ink(c), width as f32, &self.round_caps) }
        }
    }

    pub fn disc(&self, c: V2, r: f64, color: Col) {
        self.fill(&R::new(c.x - r, c.y - r, r * 2.0, r * 2.0), r, color);
    }

    /// Thin elliptical outline, drawn as the few short lines that cross `view`. A single
    /// DrawEllipse this large costs 3 to 6 ms per frame (measured with --shots).
    pub fn orbit(&self, c: V2, rx: f64, ry: f64, width: f64, color: Col, view: &R) {
        let step = (2.4 / rx.max(ry).max(1.0)).sqrt().min(0.3);
        let n = (std::f64::consts::TAU / step).ceil() as usize;
        let at = |i: usize| {
            let (s, k) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
            V2 { x: c.x + rx * k, y: c.y + ry * s }
        };
        let mut a = at(0);
        for i in 1..=n {
            let b = at(i);
            if view.contains(a) || view.contains(b) {
                self.line(a, b, width, color);
            }
            a = b;
        }
    }

    /// Soft radial light. A brush is kept for each of the few colours.
    pub fn glow(&mut self, c: V2, r: f64, color: Col) {
        let rgb = [color[0], color[1], color[2], 1.0];
        if !self.glows.iter().any(|g| g.0 == rgb) {
            if self.glows.len() >= 4 {
                self.glows.clear();
            }
            let stop = |p: f32, a: f32| D2D1_GRADIENT_STOP { position: p, color: col([rgb[0], rgb[1], rgb[2], a]) };
            let stops = [stop(0.0, 1.0), stop(0.35, 0.45), stop(0.7, 0.1), stop(1.0, 0.0)];
            let made = unsafe {
                self.dc
                    .CreateGradientStopCollection(
                        &stops,
                        D2D1_COLOR_SPACE_SRGB,
                        D2D1_COLOR_SPACE_SRGB,
                        D2D1_BUFFER_PRECISION_8BPC_UNORM,
                        D2D1_EXTEND_MODE_CLAMP,
                        D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
                    )
                    .and_then(|s| self.dc.CreateRadialGradientBrush(&Default::default(), None, &s))
            };
            self.glows.extend(made.ok().map(|b| (rgb, b)));
        }
        let Some((_, b)) = self.glows.iter().find(|g| g.0 == rgb) else { return };
        unsafe {
            b.SetCenter(pt(c.x, c.y));
            b.SetRadiusX(r as f32);
            b.SetRadiusY(r as f32);
            b.SetOpacity(color[3]);
            let e = D2D1_ELLIPSE { point: pt(c.x, c.y), radiusX: r as f32, radiusY: r as f32 };
            self.dc.FillEllipse(&e, b);
        }
    }

    pub fn clip<T>(&mut self, r: &R, f: impl FnOnce(&mut Gfx) -> T) -> T {
        self.push_clip(r);
        let out = f(self);
        self.pop_clip();
        out
    }

    /// Draws turned around a point by some degrees. Only for pictures and shapes; text goes its own way.
    pub fn turned(&mut self, c: V2, degrees: f64, f: impl FnOnce(&mut Gfx)) {
        let (sin, cos) = (degrees.to_radians().sin() as f32, degrees.to_radians().cos() as f32);
        let (x, y) = (c.x as f32, c.y as f32);
        let m = Matrix3x2 { M11: cos, M12: sin, M21: -sin, M22: cos, M31: x - x * cos + y * sin, M32: y - x * sin - y * cos };
        unsafe { self.dc.SetTransform(&m) };
        f(self);
        unsafe { self.dc.SetTransform(&Matrix3x2::identity()) };
    }

    pub fn push_clip(&self, r: &R) {
        unsafe { self.dc.PushAxisAlignedClip(&rect(r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
    }

    pub fn pop_clip(&self) {
        unsafe { self.dc.PopAxisAlignedClip() }
    }
}
