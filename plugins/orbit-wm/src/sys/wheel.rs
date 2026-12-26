//! The mouse wheel as part of a shortcut. A hook on the mouse sees every movement of it, so it is there only while a key such as
//! Win is held down. It lives on the thread of the keyboard hook.
use std::cell::Cell;
use std::ptr::{null, null_mut};

use orbit_wm::core::keys::{WHEEL_DOWN, WHEEL_UP};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::focus::nudge;
use super::hook;

/// A full notch. Touchpads and smooth wheels send many small steps.
const NOTCH: i32 = 120;
/// Windows have to move after every notch: a quick spin counts as fewer.
const REST: u32 = 120;

thread_local! {
    static HOOK: Cell<HHOOK> = const { Cell::new(null_mut()) };
    static TURNED: Cell<i32> = const { Cell::new(0) };
    static LAST: Cell<u32> = const { Cell::new(0) };
    static USED: Cell<bool> = const { Cell::new(false) };
}

pub fn listen() {
    if HOOK.get().is_null() {
        HOOK.set(unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), GetModuleHandleW(null()), 0) });
        TURNED.set(0);
        USED.set(false);
    }
}

pub fn release() {
    let hook = HOOK.replace(null_mut());
    if !hook.is_null() {
        unsafe { UnhookWindowsHookEx(hook) };
    }
}

unsafe extern "system" fn proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && w as u32 == WM_MOUSEWHEEL && turn(((*(l as *const MSLLHOOKSTRUCT)).mouseData >> 16) as i16 as i32) {
            return 1;
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
}

/// True to keep it from the window under the pointer.
fn turn(by: i32) -> bool {
    let sum = if TURNED.get().signum() == -by.signum() { by } else { TURNED.get() + by };
    let now = unsafe { GetTickCount() };
    let whole = sum.abs() >= NOTCH && now.wrapping_sub(LAST.get()) >= REST;
    if !hook::turned(if by > 0 { WHEEL_UP } else { WHEEL_DOWN }, whole) {
        return false;
    }
    TURNED.set(if sum.abs() >= NOTCH { 0 } else { sum });
    if whole {
        LAST.set(now);
    }
    if !USED.replace(true) {
        nudge(); // or letting go of Win would open Start
    }
    true
}
