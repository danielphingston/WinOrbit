//! The workspaces on the dock of PowerToys' Command Palette. It takes parts only from packaged extensions, so this is a window of
//! ours that lies right above it and is transparent but for the buttons.
use std::cell::RefCell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};

use orbit_wm::core::geom::Rect;
use orbit_wm::core::look::{DockSide, Look, Tone};
use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;
use super::windows::cloaked;

const CLASS: &str = "OrbitWmDock";
/// Sent to our main window: the number of the button that was clicked, or one of the two below for the wheel.
pub const WM_SPACE: u32 = WM_APP + 3;
pub const PREV: usize = usize::MAX;
pub const NEXT: usize = usize::MAX - 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    pub text: String,
    pub tone: Tone,
}

#[derive(Default)]
pub struct Dock {
    window: Option<HWND>,
    /// What was drawn last, and on a dock of which size.
    drawn: Option<(Vec<Button>, Rect, Look)>,
}

thread_local! {
    /// Left and right end of each button in the window, for its window procedure.
    static ENDS: RefCell<Vec<(i32, i32)>> = const { RefCell::new(vec![]) };
}

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let tell = |what: usize| unsafe {
        let main = FindWindowW(wide(crate::CLASS).as_ptr(), null());
        if !main.is_null() {
            PostMessageW(main, WM_SPACE, what, 0);
        }
    };
    match m {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => {
            let x = (l & 0xFFFF) as i16 as i32;
            if let Some(i) = ENDS.with(|e| e.borrow().iter().position(|e| (e.0..e.1).contains(&x))) {
                tell(i);
            }
        }
        WM_MOUSEWHEEL => tell(if (wp >> 16) as i16 > 0 { PREV } else { NEXT }),
        _ => return unsafe { DefWindowProcW(w, m, wp, l) },
    }
    0
}

/// The dock and its place, unless there is none, or it stands upright.
fn find() -> Option<(HWND, Rect)> {
    unsafe {
        let dock = FindWindowW(wide("WinUIDesktopWin32WindowClass").as_ptr(), wide("PowerDock").as_ptr());
        let mut r: RECT = zeroed();
        if dock.is_null() || IsWindowVisible(dock) == 0 || cloaked(dock as Win) || GetWindowRect(dock, &mut r) == 0 {
            return None;
        }
        let r = Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
        (r.w > r.h && r.h >= 12).then_some((dock, r))
    }
}

/// How much of the pixel a rounded box covers, 0 to 1.
fn cover(x: i32, y: i32, (left, right): (i32, i32), (top, bottom): (i32, i32), radius: f32) -> f32 {
    let (cx, cy) = ((left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0);
    let dx = ((x as f32 + 0.5 - cx).abs() - (right - left) as f32 / 2.0 + radius).max(0.0);
    let dy = ((y as f32 + 0.5 - cy).abs() - (bottom - top) as f32 / 2.0 + radius).max(0.0);
    (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0)
}

/// A pixel as `UpdateLayeredWindow` wants it. `text` and `shape` are coverage from 0 to 1.
fn pixel(back: u32, ink: u32, solid: f32, text: f32, shape: f32) -> u32 {
    let alpha = shape * (solid + (1.0 - solid) * text);
    let part = |shift: u32| {
        let of = |c: u32| (c >> shift & 0xFF) as f32;
        ((of(back) + (of(ink) - of(back)) * text) * alpha).round() as u32
    };
    ((alpha * 255.0).round() as u32) << 24 | part(16) << 16 | part(8) << 8 | part(0)
}

impl Dock {
    /// Shows these on the dock, if there is one.
    pub fn sync(&mut self, buttons: Vec<Button>, look: &Look) {
        let place = look.dock.zip(find()).filter(|_| !buttons.is_empty());
        let Some(((side, away), (dock, r))) = place else { return self.hide() };
        let window = match self.window {
            Some(w) => w,
            None => {
                let w = create();
                if w.is_null() {
                    return;
                }
                self.window = Some(w);
                w
            }
        };
        let now = (buttons, r, look.clone());
        unsafe {
            if self.drawn.as_ref() != Some(&now) {
                draw(window, dock, &now.0, r, look, side, away);
                self.drawn = Some(now);
            }
            // whatever covers the dock covers this too, as a game does
            let above = GetWindow(dock, GW_HWNDPREV);
            if above == window {
                // not if it is seen already: Windows then puts it right below the window in front, and so over a game
                if IsWindowVisible(window) == 0 {
                    SetWindowPos(window, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
            } else {
                let top = |w: HWND| GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
                let after = match (above.is_null() || top(above) != top(dock), top(dock)) {
                    (false, _) => above,
                    (true, true) => HWND_TOPMOST,
                    (true, false) => HWND_NOTOPMOST,
                };
                SetWindowPos(window, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER);
            }
        }
    }

    pub fn hide(&mut self) {
        if let Some(w) = self.window.filter(|_| self.drawn.take().is_some()) {
            unsafe { ShowWindow(w, SW_HIDE) };
        }
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        if let Some(w) = self.window.take() {
            unsafe { DestroyWindow(w) };
        }
    }
}

fn create() -> HWND {
    unsafe {
        let (name, hi) = (wide(CLASS), GetModuleHandleW(null()));
        let cursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: cursor, lpszClassName: name.as_ptr(), ..zeroed() });
        let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
        CreateWindowExW(ex, name.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null())
    }
}

unsafe fn draw(window: HWND, dock: HWND, buttons: &[Button], r: Rect, look: &Look, side: DockSide, away: i32) {
    unsafe {
        let dpi = GetDpiForWindow(dock).max(96);
        let px = |v: i32| v * dpi as i32 / 96;
        let mut font = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..zeroed() };
        SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, font.cbSize, &mut font as *mut _ as _, 0, dpi);
        font.lfMessageFont.lfQuality = ANTIALIASED_QUALITY; // no colours at the edges, as they are read as coverage
        let dc = CreateCompatibleDC(null_mut());
        let font = CreateFontIndirectW(&font.lfMessageFont);
        let old_font = SelectObject(dc, font as _);

        let (top, bottom) = (px(2), r.h - px(2));
        let mut x = 0;
        let ends: Vec<(i32, i32)> = buttons.iter().map(|b| {
            let (text, mut size) = (wide(&b.text), zeroed());
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
            let left = x;
            x = left + (size.cx + px(12)).max(px(24)) + px(3);
            (left, x - px(3))
        }).collect();
        let w = ends.last().map_or(1, |e| e.1);

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -r.h, biPlanes: 1, biBitCount: 32, ..zeroed() },
            ..zeroed()
        };
        let mut bits = null_mut();
        let len = usize::try_from(w).ok().and_then(|w| usize::try_from(r.h).ok()?.checked_mul(w));
        let page = if len.is_some_and(|n| n > 0) {
            CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0)
        } else {
            null_mut()
        };
        if let (Some(len), true) = (len, !page.is_null() && !bits.is_null()) {
            let old_page = SelectObject(dc, page as _);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0xFFFFFF);
            for (b, e) in buttons.iter().zip(&ends) {
                let mut at = RECT { left: e.0, top, right: e.1, bottom };
                DrawTextW(dc, wide(&b.text).as_ptr(), -1, &mut at, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
            }
            GdiFlush();
            // so far white on black: how much of each pixel is text
            let all = std::slice::from_raw_parts_mut(bits as *mut u32, len);
            let radius = px(4) as f32;
            let stride = w as usize;
            // Walk per-button columns instead of scanning all buttons per pixel; zero the gaps cleanly.
            for (b, &e) in buttons.iter().zip(&ends) {
                let (back, ink) = look.title(b.tone);
                let solid = if b.tone == Tone::Behind { 0.6 } else { 1.0 };
                for y in 0..r.h {
                    let row = (y as usize) * stride;
                    for x in e.0.max(0)..e.1.min(w) {
                        let p = &mut all[row + x as usize];
                        *p = pixel(back, ink, solid, (*p >> 8 & 0xFF) as f32 / 255.0, cover(x, y, e, (top, bottom), radius));
                    }
                }
            }
            for e in ends.windows(2) {
                for y in 0..r.h {
                    let row = (y as usize) * stride;
                    for x in e[0].1.max(0)..e[1].0.min(w) {
                        all[row + x as usize] = 0;
                    }
                }
            }
            let left = r.x + match side {
                DockSide::Left => px(away),
                DockSide::Center => (r.w - w) / 2 + px(away),
                DockSide::Right => r.w - w - px(away),
            };
            let (to, from, size) = (POINT { x: left, y: r.y }, POINT { x: 0, y: 0 }, SIZE { cx: w, cy: r.h });
            let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(window, null_mut(), &to, &size, dc, &from, 0, &how, ULW_ALPHA);
            SelectObject(dc, old_page);
        }
        DeleteObject(page as _);
        SelectObject(dc, old_font);
        DeleteObject(font as _);
        DeleteDC(dc);
        ENDS.with(|e| *e.borrow_mut() = ends);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_is_solid_inside_and_round_at_the_corners() {
        let at = |x, y| cover(x, y, (0, 24), (2, 22), 4.0);
        assert_eq!((at(12, 12), at(12, 2), at(0, 12), at(12, 1)), (1.0, 1.0, 1.0, 0.0));
        assert!(at(0, 2) < 0.3 && at(24, 12) == 0.0);
        // without text half through, with it solid; colours are never brighter than the alpha
        assert_eq!(pixel(0x204060, 0xFFFFFF, 0.5, 0.0, 1.0), 0x80102030);
        assert_eq!((pixel(0, 0xFFFFFF, 0.5, 1.0, 1.0), pixel(0xFF, 0, 1.0, 0.0, 0.0)), (0xFFFFFFFF, 0));
    }
}
