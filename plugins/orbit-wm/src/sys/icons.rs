//! Tiles with the icons of windows there is no room for. Each is one window of ours, behind the other tiles.
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::zeroed;
use std::ptr::{null, null_mut};

use orbit_wm::core::geom::Rect;
use orbit_wm::core::plan::IconTile;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::strips::{WM_TAB, fill};
use super::wide;
use super::windows::{corners, h, path};

const CLASS: &str = "OrbitWmIcons";
const BACK: u32 = 0x1C1C24;

#[derive(Default)]
pub struct IconTiles {
    live: Vec<HWND>,
    round: Option<bool>,
}

thread_local! {
    /// What each tile shows, for its window procedure.
    static SHOWN: RefCell<HashMap<isize, IconTile>> = RefCell::default();
    /// Copies of ours, as programs may destroy theirs at any time.
    static ICONS: RefCell<HashMap<Win, HICON>> = RefCell::default();
}

fn shown(w: HWND) -> Option<IconTile> {
    SHOWN.with(|s| s.try_borrow().ok()?.get(&(w as isize)).cloned())
}

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut p: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(w, &mut p);
                if let Some(t) = shown(w) {
                    paint(dc, &t);
                }
                EndPaint(w, &p);
                0
            }
            WM_ERASEBKGND => 1,
            // the focus only goes to the window that is picked
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_LBUTTONDOWN => {
                if let Some(t) = shown(w) {
                    let at = (t.rect.x + (l & 0xFFFF) as i16 as i32, t.rect.y + (l >> 16 & 0xFFFF) as i16 as i32);
                    // beside the icons it is the nearest one
                    let far = |r: &Rect| (r.middle().0 - at.0).pow(2) + (r.middle().1 - at.1).pow(2);
                    if let Some(&(win, _)) = t.wins.iter().min_by_key(|i| far(&i.1)) {
                        PostMessageW(FindWindowW(wide(crate::CLASS).as_ptr(), null()), WM_TAB, win as WPARAM, 0);
                    }
                }
                0
            }
            _ => DefWindowProcW(w, m, wp, l),
        }
    }
}

unsafe fn paint(to: HDC, t: &IconTile) {
    unsafe {
        let r = t.rect;
        // drawn aside and shown at once, or it would flicker
        let dc = CreateCompatibleDC(to);
        let page = CreateCompatibleBitmap(to, r.w, r.h);
        let old = SelectObject(dc, page as _);
        let edge = t.border.0;
        fill(dc, &RECT { left: 0, top: 0, right: r.w, bottom: r.h }, t.border.1);
        fill(dc, &RECT { left: edge, top: edge, right: r.w - edge, bottom: r.h - edge }, BACK);
        for (win, at) in &t.wins {
            DrawIconEx(dc, at.x - r.x, at.y - r.y, icon(*win, at.w), at.w, at.h, 0, null_mut(), DI_NORMAL);
        }
        BitBlt(to, 0, 0, r.w, r.h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(page as _);
        DeleteDC(dc);
    }
}

/// The icon of the window, or else that of its program.
fn icon(win: Win, size: i32) -> HICON {
    if let Some(i) = ICONS.with(|all| all.borrow().get(&win).copied()) {
        return i;
    }
    let mine = unsafe {
        let asked = |which: u32| {
            let mut got = 0;
            // a program that hangs does not hold us up
            SendMessageTimeoutW(h(win), WM_GETICON, which as WPARAM, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 50, &mut got);
            got as HICON
        };
        let mut theirs = asked(ICON_BIG);
        if theirs.is_null() {
            theirs = GetClassLongPtrW(h(win), GCLP_HICON) as HICON;
        }
        match theirs.is_null() {
            false => CopyIcon(theirs),
            true => {
                let (mut found, mut id) = (null_mut(), 0);
                let mut file = [0u16; 260];
                path(win).encode_utf16().take(259).enumerate().for_each(|(i, c)| file[i] = c);
                PrivateExtractIconsW(file.as_ptr(), 0, size, size, &mut found, &mut id, 1, 0);
                if found.is_null() { CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION)) } else { found }
            }
        }
    };
    ICONS.with(|all| all.borrow_mut().insert(win, mine));
    mine
}

impl IconTiles {
    pub fn new() -> Self {
        unsafe {
            let name = wide(CLASS);
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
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

    fn create(&self) -> HWND {
        unsafe {
            let name = wide(CLASS);
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let w = CreateWindowExW(ex, name.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            let on = 1i32;
            DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &on as *const i32 as _, 4);
            corners(w as Win, Some(self.round.unwrap_or(true)));
            w
        }
    }

    /// Those on the screen now.
    pub fn tiles(&self) -> Vec<(Win, Rect)> {
        self.live.iter().filter_map(|&w| Some((w as Win, shown(w)?.rect))).collect()
    }

    /// Shows exactly these, or with `keep` those that were there as well. `above` is the tile that they go behind, 0 if there is
    /// none. `buried` says whether a game or the like covers one of ours that should be seen.
    pub fn sync(&mut self, want: Vec<IconTile>, above: Win, buried: &dyn Fn(Win) -> bool, keep: bool) {
        // a tile stays the same window as long as it stays at its place
        let (stay, other): (Vec<HWND>, Vec<HWND>) = self.live.iter().partition(|&&w| shown(w).is_some_and(|t| want.iter().any(|n| n.rect == t.rect)));
        for &w in other.iter().filter(|_| !keep) {
            if SHOWN.with(|s| s.borrow_mut().remove(&(w as isize))).is_some() {
                unsafe { ShowWindow(w, SW_HIDE) };
            }
        }
        let mut free: Vec<HWND> = other.into_iter().filter(|&w| shown(w).is_none()).collect();
        ICONS.with(|all| all.borrow_mut().retain(|w, icon| {
            let kept = keep || want.iter().any(|t| t.wins.iter().any(|i| i.0 == *w));
            if !kept {
                unsafe { DestroyIcon(*icon) };
            }
            kept
        }));
        for t in want {
            let same = stay.iter().copied().find(|&w| shown(w).is_some_and(|s| s.rect == t.rect));
            let w = same.or_else(|| free.pop()).unwrap_or_else(|| {
                let w = self.create();
                self.live.push(w);
                w
            });
            let before = SHOWN.with(|all| all.borrow_mut().insert(w as isize, t.clone()));
            let r = t.rect;
            unsafe {
                if before.is_none() || buried(w as Win) {
                    SetWindowPos(w, h(above), r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER);
                }
                if before.as_ref() != Some(&t) {
                    InvalidateRect(w, null(), 0);
                }
            }
        }
    }
}
