//! The titles above tabs and stacked windows. Each strip is one window of ours, right behind the window of the tab in front.
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::zeroed;
use std::ptr::{null, null_mut};

use orbit_wm::core::geom::Rect;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;
use super::windows::{corners, h};

const CLASS: &str = "OrbitWmTabs";
/// Sent to our main window: the user picked the tab of this window.
pub const WM_TAB: u32 = WM_APP + 2;

#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub win: Win,
    pub text: String,
    /// On the screen, as that of the strip.
    pub rect: Rect,
    pub on: bool,
    /// 0xRRGGBB
    pub back: u32,
    pub ink: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    pub rect: Rect,
    pub faces: Vec<Face>,
}

#[derive(Default)]
pub struct Strips {
    live: Vec<HWND>,
    round: Option<bool>,
}

thread_local! {
    /// What each strip shows, for its window procedure.
    static SHOWN: RefCell<HashMap<isize, Strip>> = RefCell::default();
}

fn shown(w: HWND) -> Option<Strip> {
    SHOWN.with(|s| s.try_borrow().ok()?.get(&(w as isize)).cloned())
}

fn bgr(c: u32) -> u32 {
    c.swap_bytes() >> 8
}

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut p: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(w, &mut p);
                if let Some(s) = shown(w) {
                    paint(w, dc, &s);
                }
                EndPaint(w, &p);
                0
            }
            WM_ERASEBKGND => 1,
            // the click goes to the tab, the focus only to its window
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_LBUTTONDOWN => {
                if let Some(s) = shown(w) {
                    let at = (s.rect.x + (l & 0xFFFF) as i16 as i32, s.rect.y + (l >> 16 & 0xFFFF) as i16 as i32);
                    pick(s.faces.iter().find(|f| f.rect.contains(at)));
                }
                0
            }
            WM_MOUSEWHEEL => {
                if let Some(s) = shown(w) {
                    let on = s.faces.iter().position(|f| f.on).unwrap_or(0);
                    let to = if (wp >> 16) as i16 > 0 { on.checked_sub(1) } else { Some(on + 1) };
                    pick(to.and_then(|i| s.faces.get(i)));
                }
                0
            }
            _ => DefWindowProcW(w, m, wp, l),
        }
    }
}

fn pick(f: Option<&Face>) {
    if let Some(f) = f {
        let main = unsafe { FindWindowW(wide(crate::CLASS).as_ptr(), null()) };
        if !main.is_null() {
            unsafe { PostMessageW(main, WM_TAB, f.win as WPARAM, 0) };
        }
    }
}

unsafe fn paint(w: HWND, to: HDC, s: &Strip) {
    unsafe {
        let dpi = GetDpiForWindow(w).max(96);
        let px = |v: i32| v * dpi as i32 / 96;
        let mut look = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..zeroed() };
        SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, look.cbSize, &mut look as *mut _ as _, 0, dpi);
        // drawn aside and shown at once, or it would flicker
        let dc = CreateCompatibleDC(to);
        let page = CreateCompatibleBitmap(to, s.rect.w, s.rect.h);
        let font = CreateFontIndirectW(&look.lfMessageFont);
        let (old_page, old_font) = (SelectObject(dc, page as _), SelectObject(dc, font as _));
        SetBkMode(dc, TRANSPARENT as i32);
        for (i, f) in s.faces.iter().enumerate() {
            let (x, y) = (f.rect.x - s.rect.x, f.rect.y - s.rect.y);
            let mut r = RECT { left: x, top: y, right: x + f.rect.w, bottom: y + f.rect.h };
            fill(dc, &r, f.back);
            // a line between neighbours that look the same
            if i > 0 {
                let line = if y > 0 { RECT { bottom: y + px(1), ..r } } else { RECT { right: x + px(1), ..r } };
                fill(dc, &line, 0x101014);
            }
            (r.left, r.right) = (r.left + px(8), r.right - px(8));
            SetTextColor(dc, bgr(f.ink));
            let text = wide(&f.text);
            DrawTextW(dc, text.as_ptr(), -1, &mut r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
        }
        BitBlt(to, 0, 0, s.rect.w, s.rect.h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old_page);
        SelectObject(dc, old_font);
        DeleteObject(page as _);
        DeleteObject(font as _);
        DeleteDC(dc);
    }
}

pub(super) unsafe fn fill(dc: HDC, r: &RECT, colour: u32) {
    unsafe {
        let b = CreateSolidBrush(bgr(colour));
        FillRect(dc, r, b);
        DeleteObject(b as _);
    }
}

impl Strips {
    pub fn new() -> Self {
        unsafe {
            let name = wide(CLASS);
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: name.as_ptr(),
                ..zeroed()
            });
        }
        Self::default()
    }

    /// As the corners of the windows are.
    pub fn round(&mut self, round: Option<bool>) {
        self.round = round;
        self.live.iter().for_each(|&w| corners(w as Win, Some(round.unwrap_or(true))));
    }

    pub fn any(&self) -> bool {
        SHOWN.with(|s| !s.borrow().is_empty())
    }

    fn create(&self) -> HWND {
        unsafe {
            let name = wide(CLASS);
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let w = CreateWindowExW(ex, name.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            if !w.is_null() {
                let on = 1i32;
                DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &on as *const i32 as _, 4);
                corners(w as Win, Some(self.round.unwrap_or(true)));
            }
            w
        }
    }

    /// Shows exactly these. `behind` is what a strip has to be right behind of, given the window of its tab in front.
    pub fn sync(&mut self, want: Vec<Strip>, behind: &dyn Fn(Win) -> Win) {
        while self.live.len() < want.len() {
            let w = self.create();
            if w.is_null() {
                break;
            }
            self.live.push(w);
        }
        let used = want.len().min(self.live.len());
        for &w in &self.live[used..] {
            if SHOWN.with(|s| s.borrow_mut().remove(&(w as isize))).is_some() {
                unsafe { ShowWindow(w, SW_HIDE) };
            }
        }
        for (&w, s) in self.live.iter().zip(want) {
            let r = s.rect;
            let after = s.faces.iter().find(|f| f.on).map_or(0, |f| behind(f.win));
            let before = SHOWN.with(|all| all.borrow_mut().insert(w as isize, s.clone()));
            unsafe {
                let in_place = before.as_ref().is_some_and(|b| b.rect == r) && GetWindow(h(after), GW_HWNDNEXT) == w;
                if !in_place {
                    SetWindowPos(w, h(after), r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER);
                }
                if before.as_ref() != Some(&s) {
                    if before.is_none() {
                        // Paint immediately on first show so DWM never flashes an unpainted white redirection surface.
                        RedrawWindow(w, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
                    } else {
                        InvalidateRect(w, null(), 0);
                    }
                }
            }
        }
    }
}

impl Drop for Strips {
    fn drop(&mut self) {
        for w in self.live.drain(..) {
            SHOWN.with(|s| s.borrow_mut().remove(&(w as isize)));
            unsafe { DestroyWindow(w) };
        }
    }
}
