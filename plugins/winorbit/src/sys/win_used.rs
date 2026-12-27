//! Win used with the mouse: a click or the wheel while it is held down, after which letting go of it must not open anything.
//! A hook on the mouse sees every movement of it, so it is there only while Win is down. It lives on the keyboard hook's thread.
use std::cell::Cell;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
}

/// Win went down.
pub fn watch() {
    if HOOK.get().is_none() {
        HOOK.set(unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), None, 0) }.ok());
    }
}

/// Win is up again.
pub fn stop() {
    if let Some(hook) = HOOK.take() {
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

unsafe extern "system" fn proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let held = |vk: VIRTUAL_KEY| GetAsyncKeyState(vk.0 as i32) < 0;
        if !held(VK_LWIN) && !held(VK_RWIN) {
            stop(); // let go of while the PC was locked
        } else if matches!(w.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
            super::hook::win_used();
            stop(); // no need to keep filtering WM_MOUSEMOVE once Win is already consumed
        }
    }
    CallNextHookEx(None, code, w, l)
}
