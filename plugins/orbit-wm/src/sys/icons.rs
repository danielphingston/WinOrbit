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
                    // beside the icons it is the nearest one (i64 avoids i32 square overflow)
                    let far = |r: &Rect| (r.middle().0 as i64 - at.0 as i64).pow(2) + (r.middle().1 as i64 - at.1 as i64).pow(2);
                    if let Some(&(win, _)) = t.wins.iter().min_by_key(|i| far(&i.1)) {
                        let main = FindWindowW(wide(crate::CLASS).as_ptr(), null());
                        if !main.is_null() {
                            PostMessageW(main, WM_TAB, win as WPARAM, 0);
                        }
                    }
                }
                0
            }
            _ => DefWindowProcW(w, m, wp, l),
        }
    }
}

unsafe fn paint(to: HDC, t: &IconTile) {
    let r = t.rect;
    if r.w <= 0 || r.h <= 0 {
        return;
    }
    unsafe {
        // drawn aside and shown at once, or it would flicker
        let dc = CreateCompatibleDC(to);
        if dc.is_null() {
            return;
        }
        let page = CreateCompatibleBitmap(to, r.w, r.h);
        if !page.is_null() {
            let old = SelectObject(dc, page as _);
            let edge = t.border.0;
            fill(dc, &RECT { left: 0, top: 0, right: r.w, bottom: r.h }, t.border.1);
            fill(dc, &RECT { left: edge, top: edge, right: r.w - edge, bottom: r.h - edge }, BACK);
            for (win, at) in &t.wins {
                let ic = ICONS.with(|all| all.try_borrow().ok().and_then(|m| m.get(win).copied())).unwrap_or(null_mut());
                if !ic.is_null() {
                    DrawIconEx(dc, at.x - r.x, at.y - r.y, ic, at.w, at.h, 0, null_mut(), DI_NORMAL);
                }
            }
            BitBlt(to, 0, 0, r.w, r.h, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(page as _);
        }
        DeleteDC(dc);
    }
}

/// Resolves and caches the icon outside WM_PAINT so cross-process messages and disk I/O never run during painting.
fn ensure_icon(win: Win, size: i32) {
    if ICONS.with(|all| all.borrow().contains_key(&win)) {
        return;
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
        let copied = if !theirs.is_null() { CopyIcon(theirs) } else { null_mut() };
        if !copied.is_null() {
            copied
        } else {
            let (mut found, mut id) = (null_mut(), 0);
            let file = wide(&path(win));
            if file.len() > 1 {
                PrivateExtractIconsW(file.as_ptr(), 0, size, size, &mut found, &mut id, 1, 0);
            }
            if found.is_null() { CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION)) } else { found }
        }
    };
    if !mine.is_null() {
        let prev = ICONS.with(|all| all.borrow_mut().insert(win, mine));
        if let Some(old) = prev {
            unsafe { DestroyIcon(old) };
        }
    }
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
            if !w.is_null() {
                let on = 1i32;
                DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &on as *const i32 as _, 4);
                corners(w as Win, Some(self.round.unwrap_or(true)));
            }
            w
        }
    }

    /// Shows exactly these. `above` is the tile that they go behind, 0 if there is none. `buried` says whether a game or the
    /// like covers one of ours that should be seen.
    pub fn sync(&mut self, want: Vec<IconTile>, above: Win, buried: &dyn Fn(Win) -> bool) {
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
        ICONS.with(|all| all.borrow_mut().retain(|w, icon| {
            let kept = want.iter().any(|t| t.wins.iter().any(|i| i.0 == *w));
            if !kept {
                unsafe { DestroyIcon(*icon) };
            }
            kept
        }));
        for t in &want[..used] {
            for &(win, at) in &t.wins {
                ensure_icon(win, at.w);
            }
        }
        for (&w, t) in self.live.iter().zip(want) {
            let before = SHOWN.with(|all| all.borrow_mut().insert(w as isize, t.clone()));
            let r = t.rect;
            unsafe {
                if before.as_ref().is_none_or(|b| b.rect != r) || buried(w as Win) {
                    SetWindowPos(w, h(above), r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER);
                }
                if before.as_ref() != Some(&t) {
                    if before.is_none() {
                        RedrawWindow(w, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
                    } else {
                        InvalidateRect(w, null(), 0);
                    }
                }
            }
        }
    }
}

impl Drop for IconTiles {
    fn drop(&mut self) {
        for w in self.live.drain(..) {
            SHOWN.with(|s| s.borrow_mut().remove(&(w as isize)));
            unsafe { DestroyWindow(w) };
        }
        ICONS.with(|all| {
            for (_, ic) in all.borrow_mut().drain() {
                unsafe { DestroyIcon(ic) };
            }
        });
    }
}
