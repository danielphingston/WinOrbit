//! The coloured borders: for each window a plain one of ours in one colour, a little larger and right behind it, so that only
//! the edge is seen. Windows draws and rounds it, which costs nothing while nothing moves. It is hollow, for windows that can be
//! seen through, as terminals.
use std::collections::HashMap;
use std::mem::zeroed;
use std::ptr::{null, null_mut};

use orbit_wm::core::geom::Rect;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;
use super::windows::{corners, h};

const CLASS: &str = "OrbitWmBorder";

/// A window with the outer edge of its border and the colour (0xRRGGBB).
#[derive(Clone, Copy, PartialEq)]
pub struct Frame {
    pub win: Win,
    pub rect: Rect,
    pub width: i32,
    pub colour: u32,
}

#[derive(Default)]
pub struct Frames {
    live: HashMap<Win, (HWND, Option<Frame>)>,
    round: Option<bool>,
}

/// The colour that Windows leaves out. A border of just this one is drawn in its neighbour.
const HOLE: u32 = 0x020103;

/// Windows keeps its colours the other way around.
fn bgr(c: u32) -> u32 {
    (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF
}

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_ERASEBKGND {
            let mut r: RECT = zeroed();
            GetClientRect(w, &mut r);
            let look = GetWindowLongPtrW(w, GWLP_USERDATA) as u64;
            let brush = CreateSolidBrush(look as u32);
            FillRect(wp as HDC, &r, brush);
            DeleteObject(brush as _);
            // a pixel further in than the window begins, whose edge is smooth and that of the hole is not
            let (inside, round) = ((look >> 32) as i32 + 1, 18 * GetDpiForWindow(w).max(96) as i32 / 96);
            let hole = CreateRoundRectRgn(inside, inside, r.right - inside + 1, r.bottom - inside + 1, round, round);
            let brush = CreateSolidBrush(HOLE);
            FillRgn(wp as HDC, hole, brush);
            DeleteObject(brush as _);
            DeleteObject(hole as _);
            return 1;
        }
        DefWindowProcW(w, m, wp, l)
    }
}

impl Frames {
    pub fn new() -> Self {
        unsafe {
            let name = wide(CLASS);
            let style = CS_HREDRAW | CS_VREDRAW;
            RegisterClassW(&WNDCLASSW { style, lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(null()), lpszClassName: name.as_ptr(), ..zeroed() });
        }
        Self::default()
    }

    /// As the corners of the windows are.
    pub fn round(&mut self, round: Option<bool>) {
        self.round = round;
        self.live.values().for_each(|f| corners(f.0 as Win, Some(round.unwrap_or(true))));
    }

    fn create(&self) -> HWND {
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        unsafe {
            let name = wide(CLASS);
            let w = CreateWindowExW(ex, name.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            if !w.is_null() {
                SetLayeredWindowAttributes(w, HOLE, 255, LWA_ALPHA | LWA_COLORKEY);
                let on = 1i32;
                DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &on as *const i32 as _, 4);
                corners(w as Win, Some(self.round.unwrap_or(true)));
            }
            w
        }
    }

    /// The border shown behind this window, or else the window itself.
    pub fn behind(&self, win: Win) -> Win {
        self.live.get(&win).filter(|f| f.1.is_some()).map_or(win, |f| f.0 as Win)
    }

    /// Shows exactly these, each right behind its window.
    pub fn sync(&mut self, want: &[Frame]) {
        self.live.retain(|win, (w, shown)| {
            if want.iter().any(|f| f.win == *win) {
                return true;
            }
            unsafe {
                if IsWindow(h(*win)) == 0 {
                    DestroyWindow(*w);
                    return false;
                }
                if shown.take().is_some() {
                    ShowWindow(*w, SW_HIDE);
                }
            }
            true
        });
        for f in want {
            if !self.live.contains_key(&f.win) {
                let w = self.create();
                if w.is_null() {
                    continue;
                }
                self.live.insert(f.win, (w, None));
            }
            let Some((w, shown)) = self.live.get_mut(&f.win) else { continue };
            unsafe {
                if shown.is_none_or(|s| (s.colour, s.width) != (f.colour, f.width)) {
                    let c = Some(bgr(f.colour)).filter(|&c| c != HOLE).unwrap_or(HOLE + 1);
                    SetWindowLongPtrW(*w, GWLP_USERDATA, ((f.width as u64) << 32 | c as u64) as isize);
                    DwmSetWindowAttribute(*w, DWMWA_BORDER_COLOR as u32, &c as *const u32 as _, 4);
                    InvalidateRect(*w, null(), 1);
                }
                let in_place = shown.is_some_and(|s| s.rect == f.rect) && GetWindow(h(f.win), GW_HWNDNEXT) == *w;
                if !in_place {
                    let r = f.rect;
                    SetWindowPos(*w, h(f.win), r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER);
                }
            }
            *shown = Some(*f);
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        for (_, (w, _)) in self.live.drain() {
            unsafe { DestroyWindow(w) };
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn colours_are_turned_around() {
        assert_eq!(super::bgr(0x112233), 0x332211);
    }
}
