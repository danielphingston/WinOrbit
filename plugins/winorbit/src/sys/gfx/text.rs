//! Fonts, cached text layouts and drawing strings.

use std::hash::{DefaultHasher, Hash, Hasher};

use orbit_core::Col;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;

use super::Gfx;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Font {
    Body,
    Bold,
    Display,
    Mono,
    /// Windows' symbol font.
    Icon,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Text is laid out once at this size and scaled by the GPU transform, so zooming never
/// re-flows a string or snaps glyphs to whole pixels.
pub(super) const BASE: f32 = 32.0;

pub(super) struct Text {
    layout: IDWriteTextLayout,
    natural: f32,
    height: f32,
    limit: f32,
    pub(super) used: u64,
}

impl Gfx {
    // ---- text -------------------------------------------------------------------------

    fn layout(&mut self, s: &str, f: Font) -> Option<&mut Text> {
        let mut h = DefaultHasher::new();
        (s, f).hash(&mut h);
        let key = h.finish();
        if !self.texts.contains_key(&key) {
            let u: Vec<u16> = s.encode_utf16().collect();
            unsafe {
                let layout = self.dwrite.CreateTextLayout(&u, &self.formats[f as usize], 1e6, 1e4).ok()?;
                let mut m = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut m).ok()?;
                let t = Text { layout, natural: m.widthIncludingTrailingWhitespace, height: m.height, limit: 1e6, used: 0 };
                self.texts.insert(key, t);
            }
        }
        let frame = self.frame;
        let t = self.texts.get_mut(&key)?;
        t.used = frame;
        Some(t)
    }

    pub fn text_width(&mut self, s: &str, f: Font, px: f64) -> f64 {
        self.layout(s, f).map_or(0.0, |t| t.natural as f64 * px / BASE as f64)
    }

    /// Draws one line (or several when `s` has newlines) with its top at `y`, ellipsised to
    /// `max_w`. Returns the drawn width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &str, f: Font, px: f64, x: f64, y: f64, max_w: f64, align: Align, mut c: Col) -> f64 {
        // Sub-legible text fades out instead of popping.
        c[3] *= orbit_core::smooth(4.5, 7.5, px) as f32;
        if c[3] < 0.01 || max_w < px || s.is_empty() {
            return 0.0;
        }
        let k = px as f32 / BASE;
        let avail = max_w as f32 / k;
        let Some(t) = self.layout(s, f) else { return 0.0 };
        let limit = if t.natural <= avail { 1e6 } else { avail };
        if (t.limit - limit).abs() > 0.5 {
            t.limit = limit;
           
            unsafe { t.layout.SetMaxWidth(limit).ok() };
        }
        let width = t.natural.min(avail) * k;
        let layout = t.layout.clone();
        let x = match align {
            Align::Left => x as f32,
            Align::Center => x as f32 - width / 2.0,
            Align::Right => x as f32 - width,
        };
        unsafe {
            self.dc.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y as f32 });
            self.dc.DrawTextLayout(
                D2D_POINT_2F::default(),
                &layout,
                self.ink(c),
                D2D1_DRAW_TEXT_OPTIONS_NO_SNAP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
            self.dc.SetTransform(&Matrix3x2::identity());
        }
        width as f64
    }

    pub fn text_height(&mut self, s: &str, f: Font, px: f64) -> f64 {
        self.layout(s, f).map_or(0.0, |t| t.height as f64 * px / BASE as f64)
    }
}
