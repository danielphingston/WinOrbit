//! A picture of part of the screen as it was, whose parts Windows can show anywhere on a stage, on the graphics card.
use std::collections::HashMap;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::time::Instant;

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
        let on = 1i32;
        DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &on as *const i32 as _, 4);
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
        let mut id = 0;
        unsafe { DwmRegisterThumbnail(stage, of, &mut id) };
        Self(id)
    }

    /// `to` must not go beyond the stage: Windows would draw it in the wrong place.
    pub fn show(&self, from: Rect, to: Rect) {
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
        unsafe { DwmUnregisterThumbnail(self.0) };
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
    pub at: Instant,
    bitmap: HBITMAP,
    bits: *mut u32,
}

impl Picture {
    /// Takes about 20 ms, most of it to get what is on the screen from the graphics card.
    pub fn take(area: Rect) -> Self {
        let a = area;
        let window = window(CLASS, 0, a);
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
            let old = SelectObject(memory, bitmap);
            BitBlt(memory, 0, 0, a.w, a.h, screen, a.x, a.y, SRCCOPY);
            SelectObject(memory, old);
            DeleteDC(memory);
            ReleaseDC(null_mut(), screen);
            GdiFlush();
            let new = Self { window, area, at: Instant::now(), bitmap, bits: bits as _ };
            new.copy(Rect::new(0, 0, a.w, a.h));
            new
        }
    }

    /// The tiles in it that are to fly.
    pub fn cut(&self, f: &Flight) -> Vec<Cut> {
        let a = self.area;
        if self.bits.is_null() {
            return vec![];
        }
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, (a.w * a.h) as usize) };
        let mut cuts = vec![];
        for &tile in &f.tiles {
            let r = f.tile(tile, 0.0);
            let at = Rect::new(r.x - a.x, r.y - a.y, r.w, (r.h - EDGE).max(1));
            let patch = Rect::new(at.x + at.w / 2, at.bottom() + 1, EDGE - 2, EDGE - 2);
            if !Rect::new(0, 0, a.w, a.h).covers(&patch) {
                continue;
            }
            let colour = plain(pixels, a, at);
            for y in patch.y..patch.bottom() {
                let row = (y * a.w) as usize;
                pixels[row + patch.x as usize..row + patch.right() as usize].fill(colour);
            }
            self.copy(patch);
            cuts.push(Cut { tile, at, patch: patch.inset(2) });
        }
        cuts
    }

    /// Brings part of the pixels to the window.
    fn copy(&self, r: Rect) {
        unsafe {
            let to = GetDC(self.window);
            let memory = CreateCompatibleDC(to);
            let old = SelectObject(memory, self.bitmap);
            BitBlt(to, r.x, r.y, r.w, r.h, memory, r.x, r.y, SRCCOPY);
            SelectObject(memory, old);
            DeleteDC(memory);
            ReleaseDC(self.window, to);
            GdiFlush();
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
            DeleteObject(self.bitmap);
        }
    }
}

/// The colour behind what is in a tile: the one seen most, or something like it.
fn plain(pixels: &[u32], area: Rect, r: Rect) -> u32 {
    const N: i32 = 24;
    let seen = |i: i32| {
        let (x, y) = (r.x + r.w * (2 * (i % N) + 1) / (2 * N), r.y + r.h * (2 * (i / N) + 1) / (2 * N));
        pixels.get((y * area.w + x) as usize).copied().unwrap_or(0)
    };
    let all: Vec<u32> = (0..N * N).map(seen).collect();
    let mut like: HashMap<u32, Vec<u32>> = HashMap::new();
    all.iter().for_each(|&p| like.entry(p >> 4 & 0x0F0F0F).or_default().push(p));
    let most = like.into_values().max_by_key(Vec::len).unwrap_or_default();
    let mean = |shift: u32| most.iter().map(|p| p >> shift & 0xFF).sum::<u32>() / most.len().max(1) as u32;
    0xFF << 24 | mean(16) << 16 | mean(8) << 8 | mean(0) // opaque, or Windows leaves it out
}
