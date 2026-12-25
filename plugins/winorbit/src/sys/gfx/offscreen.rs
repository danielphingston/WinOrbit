//! Render targets without a window, read back to memory.

use std::mem::ManuallyDrop;

use orbit_core::Col;
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

use super::{Gfx, Pixels, FORMAT};

pub struct Offscreen {
    target: ID2D1Bitmap1,
    cpu: ID2D1Bitmap1,
    size: (u32, u32),
}

impl Gfx {
    /// Render target without a window, for tests and screenshots.
    pub fn offscreen(&self, w: u32, h: u32) -> Result<Offscreen> {
        let make = |opts| {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: FORMAT,
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: opts,
                colorContext: ManuallyDrop::new(None),
            };
            unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &props) }
        };
        Ok(Offscreen {
            target: make(D2D1_BITMAP_OPTIONS_TARGET)?,
            cpu: make(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?,
            size: (w, h),
        })
    }

    pub fn begin_offscreen(&mut self, o: &Offscreen, clear: Col) {
        self.begin_on(Some(&o.target), clear);
    }

    pub fn read(&self, o: &Offscreen) -> Result<Pixels> {
        let (w, h) = o.size;
        unsafe {
            o.cpu.CopyFromBitmap(None, &o.target, None)?;
            let m = o.cpu.Map(D2D1_MAP_OPTIONS_READ)?;
            let row = w as usize * 4;
            let mut data = Vec::with_capacity(row * h as usize);
            for y in 0..h as usize {
                data.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), row));
            }
            o.cpu.Unmap()?;
            Ok(Pixels { w, h, data })
        }
    }
}
