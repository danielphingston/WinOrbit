//! A picture of part of the screen as it was, whose parts Windows can show anywhere on a stage, on the graphics card.
use std::collections::HashMap;
use std::mem::zeroed;
use std::ptr::{null, null_mut};

use orbit_wm::core::flight::{Flight, Tile};
use orbit_wm::core::geom::Rect;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;

pub const CLASS: &str = "OrbitWmPicture";
/// The lower edge of a tile that is left out: the border around it and its round corners. A patch of plain colour takes its place,
/// as Windows draws nothing beyond the screen.
const EDGE: i32 = 10;

pub fn window(class: &str, ex: u32, r: Rect) -> HWND {
    unsafe {
        let ex = ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let w = CreateWindowExW(ex, wide(class).as_ptr(), null(), WS_POPUP, r.x, r.y, r.w, r.h, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        if !w.is_null() {
            let on = 1i32;
            DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &on as *const i32 as _, 4);
        }
        w
    }
}

fn rect(r: Rect) -> RECT {
    RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

/// Part of a window, shown on a stage. A later one lies over those before it.
pub struct Layer(isize);

impl Layer {
    pub fn new(stage: HWND, of: HWND) -> Self {
        if stage.is_null() || of.is_null() {
            return Self(0);
        }
        let mut id = 0;
        if unsafe { DwmRegisterThumbnail(stage, of, &mut id) } < 0 {
            return Self(0);
        }
        Self(id)
    }

    /// `to` must not go beyond the stage: Windows would draw it in the wrong place.
    pub fn show(&self, from: Rect, to: Rect) {
        if self.0 == 0 {
            return;
        }
        let mut p: DWM_THUMBNAIL_PROPERTIES = unsafe { zeroed() };
        p.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE;
        (p.rcSource, p.rcDestination) = (rect(from), rect(to));
        p.fVisible = (to.w > 0 && to.h > 0 && from.w > 0 && from.h > 0) as i32;
        unsafe { DwmUpdateThumbnailProperties(self.0, &p) };
    }

    pub fn hide(&self) {
        self.show(Rect::default(), Rect::default());
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { DwmUnregisterThumbnail(self.0) };
        }
    }
}

/// A tile in the picture, as it was.
#[derive(Clone, Copy)]
pub struct Cut {
    pub tile: Tile,
    /// In the picture, without its lower edge.
    pub at: Rect,
    /// Where its colour is in the picture.
    pub patch: Rect,
}

/// It is on a window of its own that nobody sees.
pub struct Picture {
    pub window: HWND,
    pub area: Rect,
    bitmap: HBITMAP,
    bits: *mut u32,
}

impl Picture {
    /// Takes about 20 ms, most of it to get what is on the screen from the graphics card.
    pub fn take(area: Rect) -> Self {
        let a = area;
        if a.w <= 0 || a.h <= 0 || usize::try_from(a.w).ok().and_then(|w| usize::try_from(a.h).ok()?.checked_mul(w)).is_none() {
            return Self { window: null_mut(), area, bitmap: null_mut(), bits: null_mut() };
        }
        let window = window(CLASS, 0, a);
        if window.is_null() {
            return Self { window, area, bitmap: null_mut(), bits: null_mut() };
        }
        unsafe {
            let (on, square) = (1i32, DWMWCP_DONOTROUND);
            DwmSetWindowAttribute(window, DWMWA_CLOAK as u32, &on as *const i32 as _, 4);
            DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &square as *const i32 as _, 4);
            ShowWindow(window, SW_SHOWNOACTIVATE);
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: a.w, biHeight: -a.h, biPlanes: 1, biBitCount: 32, ..zeroed() };
            let screen = GetDC(null_mut());
            let memory = CreateCompatibleDC(screen);
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !memory.is_null() && !bitmap.is_null() {
                let old = SelectObject(memory, bitmap);
                BitBlt(memory, 0, 0, a.w, a.h, screen, a.x, a.y, SRCCOPY);
                SelectObject(memory, old);
            }
            if !memory.is_null() {
                DeleteDC(memory);
            }
            ReleaseDC(null_mut(), screen);
            GdiFlush();
            let new = Self { window, area, bitmap, bits: bits as _ };
            new.copy(Rect::new(0, 0, a.w, a.h));
            new
        }
    }

    /// The tiles in it that are to fly.
    pub fn cut(&mut self, f: &Flight) -> Vec<Cut> {
        let a = self.area;
        let Some(len) = usize::try_from(a.w).ok().and_then(|w| usize::try_from(a.h).ok()?.checked_mul(w)) else {
            return vec![];
        };
        if self.bits.is_null() || self.window.is_null() || self.bitmap.is_null() || len == 0 {
            return vec![];
        }
        let mut cuts = vec![];
        for &tile in &f.tiles {
            let r = f.tile(tile, 0.0);
            let at = Rect::new(r.x - a.x, r.y - a.y, r.w, (r.h - EDGE).max(1));
            let patch = Rect::new(at.x + at.w / 2, at.bottom() + 1, EDGE - 2, EDGE - 2);
            if !Rect::new(0, 0, a.w, a.h).covers(&patch) {
                continue;
            }
            // Scope the mutable DIB slice so it ends before `self.copy(patch)` reads the same bitmap via GDI.
            {
                let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, len) };
                let colour = plain(pixels, a, at);
                for y in patch.y..patch.bottom() {
                    let row = (y as usize) * (a.w as usize);
                    pixels[row + patch.x as usize..row + patch.right() as usize].fill(colour);
                }
            }
            self.copy(patch);
            cuts.push(Cut { tile, at, patch: patch.inset(2) });
        }
        cuts
    }

    /// Brings part of the pixels to the window.
    fn copy(&self, r: Rect) {
        if self.window.is_null() || self.bitmap.is_null() || r.w <= 0 || r.h <= 0 {
            return;
        }
        unsafe {
            let to = GetDC(self.window);
            if to.is_null() {
                return;
            }
            let memory = CreateCompatibleDC(to);
            if !memory.is_null() {
                let old = SelectObject(memory, self.bitmap);
                BitBlt(to, r.x, r.y, r.w, r.h, memory, r.x, r.y, SRCCOPY);
                SelectObject(memory, old);
                DeleteDC(memory);
            }
            ReleaseDC(self.window, to);
            GdiFlush();
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            if !self.window.is_null() {
                DestroyWindow(self.window);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}

/// The colour behind what is in a tile: the one seen most, or something like it.
fn plain(pixels: &[u32], area: Rect, r: Rect) -> u32 {
    const N: i32 = 24;
    // Bucket by top 4 bits of each channel, storing (count, sum_r, sum_g, sum_b) without inner Vec allocations.
    let mut like: HashMap<u32, (u32, u32, u32, u32)> = HashMap::new();
    for i in 0..N * N {
        let x = r.x + r.w * (2 * (i % N) + 1) / (2 * N);
        let y = r.y + r.h * (2 * (i / N) + 1) / (2 * N);
        let p = if x >= 0 && x < area.w && y >= 0 && y < area.h {
            pixels.get((y as usize) * (area.w as usize) + x as usize).copied().unwrap_or(0)
        } else {
            0
        };
        let e = like.entry(p >> 4 & 0x0F0F0F).or_default();
        e.0 += 1;
        e.1 += p >> 16 & 0xFF;
        e.2 += p >> 8 & 0xFF;
        e.3 += p & 0xFF;
    }
    let (n, sr, sg, sb) = like.into_values().max_by_key(|v| v.0).unwrap_or((1, 0, 0, 0));
    let d = n.max(1);
    0xFF << 24 | (sr / d) << 16 | (sg / d) << 8 | (sb / d) // opaque, or Windows leaves it out
}
