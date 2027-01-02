//! Hides Explorer's taskbar while the map runs, and always gives it back.
//!
//! The taskbar goes into auto-hide, so that Explorer hands its space to the windows, and its
//! window is hidden. A second copy of this program waits for the map to end, however that
//! happens, and undoes both. The mode the user had is kept in a file for that.
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{shell, winrust};

static WANTED: AtomicBool = AtomicBool::new(false);
static ONLY_WS1: AtomicBool = AtomicBool::new(false);
static GUARD: Mutex<Option<Child>> = Mutex::new(None);
static TEND: Mutex<()> = Mutex::new(());

/// Updates taskbar hiding settings: hide everywhere, or show only on Workspace 1 while tiling.
pub fn sync(hide_all: bool, only_ws1: bool) {
    WANTED.store(hide_all, Relaxed);
    ONLY_WS1.store(only_ws1, Relaxed);
    super::bars::wake();
}

/// Pure decision: whether Explorer's taskbar should be hidden right now.
fn should_hide(hide_all: bool, only_ws1: bool, on_ws1: Option<bool>) -> bool {
    match (hide_all, only_ws1, on_ws1) {
        (_, true, Some(on_1)) => !on_1,
        (true, _, _) => true,
        _ => false,
    }
}

/// Whether the taskbar is ours to hide right now. WinRust's bar does that itself.
pub fn hiding() -> bool {
    !winrust::running() && should_hide(WANTED.load(Relaxed), ONLY_WS1.load(Relaxed), super::tiling::on_workspace1())
}

/// Whether taskbar-only-on-Workspace-1 mode is actively controlling Explorer's taskbar (requires tiling running).
pub fn ws1_active() -> bool {
    ONLY_WS1.load(Relaxed) && super::tiling::on_workspace1().is_some()
}

/// Called every now and then: Explorer shows its taskbar again by itself. Returns true when visibility changed.
pub fn tend() -> bool {
    let _lock = TEND.lock().unwrap_or_else(|e| e.into_inner());
    if winrust::running() {
        return false;
    }
    let bars = all();
    if bars.is_empty() {
        return false;
    }
    let only_ws1 = ONLY_WS1.load(Relaxed);
    let on_ws1 = super::tiling::on_workspace1();
    let ws1_active = only_ws1 && on_ws1.is_some();
    let want_hidden = should_hide(WANTED.load(Relaxed), only_ws1, on_ws1);
    if !want_hidden {
        if note().is_file() {
            give_back_bars(&bars);
            return true;
        }
        // Only unhide our SW_HIDE on Workspace 1; never touch Windows' own ABS_AUTOHIDE setting.
        if ws1_active && bars.iter().any(|&b| !unsafe { IsWindowVisible(b) }.as_bool()) {
            show_bars(&bars);
            return true;
        }
        false
    } else if guarded() {
        let was_visible = bars.iter().any(|&b| unsafe { IsWindowVisible(b) }.as_bool());
        put_away(&bars, ws1_active);
        was_visible
    } else {
        false
    }
}

fn put_away(bars: &[HWND], ws1_active: bool) {
    for &bar in bars {
        if !note().is_file() {
            let mode = state(bar);
            if std::fs::write(note(), mode.to_string()).is_err() {
                return; // it could not be given back the way it was
            }
        }
        // In active workspace-1 mode, hide Shell_TrayWnd directly without toggling ABM_SETSTATE(ABS_AUTOHIDE):
        // orbit-wm reclaims the hidden taskbar edge on Workspaces 2+ and avoids Explorer's slide animation.
        if unsafe { IsWindowVisible(bar) }.as_bool() {
            let _ = unsafe { ShowWindowAsync(bar, SW_HIDE) };
        }
        if !ws1_active && state(bar) & ABS_AUTOHIDE as usize == 0 {
            set_state(bar, ABS_AUTOHIDE as usize);
            let _ = unsafe { ShowWindowAsync(bar, SW_HIDE) };
        }
    }
}

/// Shows the taskbar in the mode it had.
pub fn give_back() {
    give_back_bars(&all());
    super::bars::update_now();
}

fn show_bars(bars: &[HWND]) {
    for &bar in bars {
        unsafe {
            let _ = ShowWindowAsync(bar, SW_SHOWNA);
            let _ = SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

fn give_back_bars(bars: &[HWND]) {
    let mode = std::fs::read_to_string(note()).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(ABS_ALWAYSONTOP as usize);
    for &bar in bars {
        let _ = unsafe { ShowWindowAsync(bar, SW_SHOWNA) };
        if state(bar) != mode {
            set_state(bar, mode);
        }
        unsafe {
            let _ = ShowWindowAsync(bar, SW_SHOWNA);
            let _ = SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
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
    let me = unsafe { GetCurrentProcessId() };
    let mut found = vec![];
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut last = HWND::default();
        while let Ok(h) = unsafe { FindWindowExW(None, last, class, PCWSTR::null()) } {
            if h.is_invalid() {
                break;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            if pid != me {
                found.push(h);
            }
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

#[cfg(test)]
mod tests {
    use super::should_hide;

    #[test]
    fn taskbar_only_on_workspace1_hides_on_other_workspaces() {
        assert!(!should_hide(false, false, None));
        assert!(should_hide(true, false, None));
        assert!(should_hide(true, false, Some(true)));
        assert!(!should_hide(false, true, Some(true)));
        assert!(should_hide(false, true, Some(false)));
        assert!(!should_hide(true, true, Some(true)));
        assert!(should_hide(true, true, Some(false)));
        assert!(!should_hide(false, true, None));
        assert!(should_hide(true, true, None));
    }
}
