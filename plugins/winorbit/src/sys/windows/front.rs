//! Giving a window the foreground, which Windows guards, and what has it.
use orbit_core::R;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::sys::{hook, keys, winrust};

/// Tries it with our own rights. Only a program with administrator rights should `share` the
/// input of the window in front: for others it changes nothing.
pub fn take(win: HWND, share: bool) -> bool {
    unsafe {
        let before = GetForegroundWindow();
        if before == win {
            return true;
        }
        // The answer alone is not enough: Windows can say yes and leave everything as it was.
        let took = || SetForegroundWindow(win).as_bool() && GetForegroundWindow() != before;
        if took() {
            return true;
        }
        hook::nudge();
        if took() || !share {
            return GetForegroundWindow() != before;
        }
        let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(before, None));
        let shared = other != 0 && AttachThreadInput(me, other, true).as_bool();
        let _ = BringWindowToTop(win);
        let done = took();
        if shared {
            let _ = AttachThreadInput(me, other, false);
        }
        done
    }
}

/// Whether a game, a film or the like has the whole monitor. Windows' own answer
/// (SHQueryUserNotificationState) also says yes for a docked bar.
pub fn full_screen_in_front() -> bool {
    unsafe {
        let h = GetForegroundWindow();
        let mut r = RECT::default();
        // A maximised window can cover everything too when no bar takes up space.
        if h.is_invalid() || IsZoomed(h).as_bool() || GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let mut name = [0u16; 32];
        let n = GetClassNameW(h, &mut name) as usize;
        let desktop = matches!(String::from_utf16_lossy(&name[..n]).as_str(), "Progman" | "WorkerW" | "WinOrbitMap");
        let screen = super::monitor_rects(h).0;
        !desktop && covers(&super::to_r(r), &screen)
    }
}

fn covers(win: &R, screen: &R) -> bool {
    win.x <= screen.x && win.y <= screen.y && win.right() >= screen.right() && win.bottom() >= screen.bottom()
}

/// Gives a window the foreground. Windows refuses that to us while an administrator window has
/// it. Our key listener or WinRust's bar have the rights to do it then.
pub fn to_front(win: HWND) {
    if take(win, false) {
        return;
    }
    let helped = keys::bring(win) || winrust::bring(win);
    crate::store::log(&format!("the foreground was refused; helper asked: {helped}"));
    // Without the keyboard it can at least be seen: passing through "always on top" puts it
    // above all normal windows, which needs no permission.
    unsafe {
        if GetWindowLongW(win, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {
            for z in [HWND_TOPMOST, HWND_NOTOPMOST] {
                let _ = SetWindowPos(win, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
        }
    }
}
