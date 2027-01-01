//! Decoded pictures on the GPU.

use std::mem::ManuallyDrop;

use orbit_core::R;
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Foundation::{E_FAIL, HANDLE};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::IDXGISurface;

use super::{rect, Gfx, Pixels, FORMAT};

pub struct Image {
    brush: ID2D1BitmapBrush1,
    pub w: f32,
    pub h: f32,
}

impl Gfx {
    pub fn image(&self, p: &Pixels) -> Result<Image> {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: FORMAT,
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                colorContext: ManuallyDrop::new(None),
            };
            let bmp = self.dc.CreateBitmap(
                D2D_SIZE_U { width: p.w, height: p.h },
                Some(p.data.as_ptr() as _),
                p.w * 4,
                &props,
            )?;
            self.brush_of(&bmp, p.w, p.h)
        }
    }

    /// A texture that another device draws on.
    pub fn shared_image(&self, handle: isize) -> Result<Image> {
        unsafe {
            let mut t: Option<ID3D11Texture2D> = None;
            self.d3d.OpenSharedResource(HANDLE(handle as _), &mut t)?;
            let surface: IDXGISurface = t.ok_or(E_FAIL)?.cast()?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { alphaMode: D2D1_ALPHA_MODE_IGNORE, ..FORMAT },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                colorContext: ManuallyDrop::new(None),
            };
            let bmp = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            let size = bmp.GetPixelSize();
            self.brush_of(&bmp, size.width, size.height)
        }
    }

    unsafe fn brush_of(&self, bmp: &ID2D1Bitmap1, w: u32, h: u32) -> Result<Image> {
            let brush = self.dc.CreateBitmapBrush(
                bmp,
                Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 {
                    extendModeX: D2D1_EXTEND_MODE_CLAMP,
                    extendModeY: D2D1_EXTEND_MODE_CLAMP,
                    interpolationMode: D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR,
                }),
                None,
            )?;
            Ok(Image { brush, w: w as f32, h: h as f32 })
    }

    /// Draws `img` covering `r` (cropping the overflow) with rounded corners.
    pub fn draw_image(&self, img: &Image, r: &R, radius: f64, alpha: f32) {
        if alpha < 0.004 || r.w < 0.5 || r.h < 0.5 {
            return;
        }
        let k = (r.w as f32 / img.w).max(r.h as f32 / img.h);
        let c = r.center();
        let m = Matrix3x2 {
            M11: k,
            M12: 0.0,
            M21: 0.0,
            M22: k,
            M31: c.x as f32 - img.w * k / 2.0,
            M32: c.y as f32 - img.h * k / 2.0,
        };
        unsafe {
            img.brush.SetTransform(&m);
            img.brush.SetOpacity(alpha);
            if radius < 0.6 {
                self.dc.FillRectangle(&rect(r), &img.brush);
            } else {
                let rr = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius as f32, radiusY: radius as f32 };
                self.dc.FillRoundedRectangle(&rr, &img.brush);
            }
        }
    }
}
