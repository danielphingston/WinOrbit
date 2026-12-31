//! Giving a window the foreground, which Windows guards, and what has it.
use orbit_core::R;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::sys::{hook, keys, winrust};

#[link(name = "gdi32")]
unsafe extern "system" {
    /// TRUE while any device owns a video present source exclusively (d3dkmthk.h).
    fn D3DKMTCheckExclusiveOwnership() -> u8;
}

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

fn owns_screen(quns: Option<i32>, kernel: bool) -> bool {
    kernel || quns == Some(QUNS_RUNNING_D3D_FULL_SCREEN.0)
}

/// True when a Direct3D game owns a display exclusively (even if foreground briefly transitions).
pub fn exclusive_fullscreen() -> bool {
    unsafe {
        let quns = SHQueryUserNotificationState().ok().map(|q| q.0);
        owns_screen(quns, D3DKMTCheckExclusiveOwnership() != 0)
    }
}

/// Whether `h` covers its whole monitor as a fullscreen game or video (excluding desktop & framed maximised apps).
pub fn is_fullscreen_window(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        if h.is_invalid() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || maximised(h) || GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let mut name = [0u16; 32];
        let n = GetClassNameW(h, &mut name) as usize;
        let desktop = matches!(String::from_utf16_lossy(&name[..n]).as_str(), "Progman" | "WorkerW" | "WinOrbitMap" | "WinOrbitHud");
        let screen = super::monitor_rects(h).0;
        !desktop && covers(&super::to_r(r), &screen)
    }
}

/// Whether a game, a film or the like has the whole monitor. Windows' QUNS_BUSY also fires for a docked bar,
/// so we only combine exclusive D3D ownership with geometric fullscreen detection.
pub fn full_screen_in_front() -> bool {
    exclusive_fullscreen() || is_fullscreen_window(unsafe { GetForegroundWindow() })
}

/// Maximised as programs are, which can cover everything too when no bar takes up space. Some
/// games (Call of Duty) also count as maximised for Windows, but without any frame.
pub fn maximised(h: HWND) -> bool {
    unsafe { IsZoomed(h).as_bool() && framed(GetWindowLongW(h, GWL_STYLE) as u32) }
}

fn framed(style: u32) -> bool {
    style & (WS_CAPTION | WS_THICKFRAME).0 != 0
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_maximised_game_has_no_frame() {
        assert!(!framed(0x1500_0000)); // Call of Duty
        assert!(framed(0x15C7_0000) && framed(0x17CF_0000)); // Claude, a browser
        assert!(framed(0x9504_0000)); // draws its own title bar
    }

    #[test]
    fn exclusive_screen_ownership_ignores_quns_busy() {
        assert!(owns_screen(Some(3), false));
        assert!(owns_screen(Some(5), true));
        assert!(owns_screen(None, true));
        for q in [None, Some(1), Some(2), Some(4), Some(5), Some(6), Some(7)] {
            assert!(!owns_screen(q, false), "{q:?}");
        }
    }
}
