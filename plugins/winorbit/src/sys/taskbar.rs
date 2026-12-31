//! Hides Explorer's taskbar while the map runs, and always gives it back.
//!
//! The taskbar goes into auto-hide, so that Explorer hands its space to the windows, and its
//! window is hidden. A second copy of this program waits for the map to end, however that
//! happens, and undoes both. The mode the user had is kept in a file for that.
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{from_wide, shell, winrust};

static WANTED: AtomicBool = AtomicBool::new(false);
static GUARD: Mutex<Option<Child>> = Mutex::new(None);
static PEEK: Mutex<Option<Instant>> = Mutex::new(None);

/// The setting. [`tend`] carries it out.
pub fn hide(on: bool) {
    WANTED.store(on, Relaxed);
}

/// Whether the taskbar is ours to hide. WinRust's bar does that itself.
pub fn hiding() -> bool {
    WANTED.load(Relaxed) && !winrust::running()
}

/// Temporarily shows Explorer's taskbar so the user can interact with the system tray overflow.
pub fn peek() {
    *PEEK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + Duration::from_secs(3));
    for bar in all() {
        unsafe {
            let _ = ShowWindowAsync(bar, SW_SHOWNA);
            let _ = SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

fn peeking() -> bool {
    let mut g = PEEK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(until) = *g else { return false };
    if Instant::now() < until || tray_popup_active() {
        return true;
    }
    *g = None;
    false
}

fn tray_popup_active() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return false;
        }
        let mut buf = [0u16; 128];
        let n = GetClassNameW(fg, &mut buf);
        matches!(
            from_wide(&buf[..n.max(0) as usize]).as_str(),
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "XamlExplorerHostIslandWindow"
                | "#32768"
        )
    }
}

/// Called every now and then: Explorer shows its taskbar again by itself.
pub fn tend() {
    if winrust::running() || all().is_empty() {
        return;
    }
    if !WANTED.load(Relaxed) {
        if note().is_file() {
            give_back();
        }
    } else if !peeking() && guarded() {
        put_away();
    }
}

fn put_away() {
    for bar in all() {
        let mode = state(bar);
        if mode & ABS_AUTOHIDE as usize == 0 {
            if !note().is_file() && std::fs::write(note(), mode.to_string()).is_err() {
                return; // it could not be given back the way it was
            }
            set_state(bar, ABS_AUTOHIDE as usize);
        } else if !note().is_file() {
            let _ = std::fs::write(note(), mode.to_string()); // the user hides it like this too
        }
        if unsafe { IsWindowVisible(bar) }.as_bool() {
            let _ = unsafe { ShowWindowAsync(bar, SW_HIDE) };
        }
    }
}

/// Shows the taskbar in the mode it had.
pub fn give_back() {
    let mode = std::fs::read_to_string(note()).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(ABS_ALWAYSONTOP as usize);
    for bar in all() {
        set_state(bar, mode);
        let _ = unsafe { ShowWindowAsync(bar, SW_SHOWNA) };
    }
    let _ = std::fs::remove_file(note());
}

/// The guard itself: waits for the map to end.
pub fn guard(map: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, map) {
            WaitForSingleObject(p, INFINITE);
            let _ = CloseHandle(p);
        }
    }
    // WinRust's bar hides the taskbar for itself.
    if note().is_file() && !winrust::running() {
        give_back();
    }
}

/// Starts the guard unless it runs. Without one nothing is hidden.
fn guarded() -> bool {
    let mut guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
        return true;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    *guard = std::process::Command::new(exe).args(["--guard-taskbar", &std::process::id().to_string()]).spawn().ok();
    guard.is_some()
}

fn note() -> PathBuf {
    shell::app_data().join("taskbar.txt")
}

fn all() -> Vec<HWND> {
    let mut found = vec![];
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut last = HWND::default();
        while let Ok(h) = unsafe { FindWindowExW(None, last, class, PCWSTR::null()) } {
            if h.is_invalid() {
                break;
            }
            found.push(h);
            last = h;
        }
    }
    found
}

fn data(bar: HWND, mode: usize) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: bar, lParam: LPARAM(mode as isize), ..Default::default() }
}

fn state(bar: HWND) -> usize {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(bar, 0)) }
}

fn set_state(bar: HWND, mode: usize) {
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data(bar, mode)) };
}
