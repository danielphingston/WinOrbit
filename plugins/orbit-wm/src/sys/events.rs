//! What happens to the windows of other programs, as Windows reports it.
use std::cell::RefCell;
use std::ptr::null_mut;

use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// Has come to the front.
    Front,
    /// The mouse takes hold of a window, and lets go of it.
    Grabbed,
    Released,
    /// May be a new window.
    Shown,
    /// Closed, hidden or minimised.
    Gone,
}

thread_local! {
    static HOOKS: RefCell<Vec<HWINEVENTHOOK>> = const { RefCell::new(Vec::new()) };
}

/// The reports arrive on this thread, between its messages.
pub fn listen() {
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ];
    for (from, to) in ranges {
        let how = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let h = unsafe { SetWinEventHook(from, to, null_mut(), Some(proc), 0, 0, how) };
        if h.is_null() {
            crate::log(&format!("no reports of the events from {from:#x}"));
        } else {
            HOOKS.with(|all| all.borrow_mut().push(h));
        }
    }
}

/// Unhooks all WinEvent hooks installed on this thread.
pub fn stop() {
    HOOKS.with(|all| {
        for h in all.borrow_mut().drain(..) {
            unsafe { UnhookWinEvent(h) };
        }
    });
}

unsafe extern "system" fn proc(_: HWINEVENTHOOK, ev: u32, w: HWND, object: i32, child: i32, _: u32, _: u32) {
    if w.is_null() || object != OBJID_WINDOW || child != 0 {
        return;
    }
    let what = match ev {
        EVENT_SYSTEM_FOREGROUND => Event::Front,
        EVENT_SYSTEM_MOVESIZESTART => Event::Grabbed,
        EVENT_SYSTEM_MOVESIZEEND => Event::Released,
        EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED | EVENT_SYSTEM_MINIMIZEEND => Event::Shown,
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED | EVENT_SYSTEM_MINIMIZESTART => Event::Gone,
        _ => return,
    };
    // buttons and the like inside a window are reported too
    if what == Event::Shown && unsafe { GetAncestor(w, GA_ROOT) } != w {
        return;
    }
    crate::app::event(what, w as Win);
}
