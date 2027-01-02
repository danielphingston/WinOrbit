//! Keeps windows clear of docked bars such as the PowerToys Dock.
//!
//! Normally Explorer reserves the space such a bar asks for. Without Explorer nobody does, and
//! WinRust's bar sets the space for itself alone, so that others lose theirs. Here a slow poll
//! looks for bars and sets each monitor's work area, which is what maximised windows and tiling
//! respect.
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use orbit_core::R;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::swap::explorer_running;
use super::windows::{full_screen_in_front, maximised, monitor_at, monitor_rects, outer_rect};
use super::{from_wide, taskbar, winrust};

static WAKE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Registered message posted by `orbit-wm` whenever Workspace 1 active state changes.
pub fn workspace_message() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("OrbitWmOn1Changed")) })
}

/// Immediately wakes the taskbar/work-area watcher (e.g. on workspace switch or setting toggle).
pub fn wake() {
    let mut pending = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    *pending = true;
    WAKE.1.notify_one();
}

/// Immediately recomputes monitor work areas (e.g. when restoring the taskbar on exit).
pub(super) fn update_now() {
    update();
}

/// Starts watching. The thread lives as long as the program.
pub fn watch() {
    std::thread::spawn(|| {
        let mut fast = 0u8;
        loop {
            // Stay completely hands-off while a fullscreen game or video owns the screen so we never
            // knock DWM out of Independent Flip / MPO with SPI_SETWORKAREA or HWND_TOPMOST changes.
            if !full_screen_in_front() {
                let changed = taskbar::tend();
                if changed {
                    fast = 3; // follow up briefly in case Explorer re-shows Shell_TrayWnd right after a switch
                }
                // With its taskbar on the screen Explorer manages the work area. In active workspace-1 mode we only
                // SW_HIDE/SW_SHOWNA Shell_TrayWnd and let orbit-wm reclaim that edge on Workspaces 2+ so we
                // never fight Explorer over SPI_SETWORKAREA.
                if !explorer_running() || (taskbar::hiding() && !taskbar::ws1_active()) || (winrust::running() && !winrust::bar_shown()) {
                    update();
                }
            }
            let wait = if fast > 0 {
                fast -= 1;
                Duration::from_millis(60)
            } else {
                Duration::from_millis(800)
            };
            let mut pending = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
            if !*pending {
                let (guard, _) = WAKE.1.wait_timeout(pending, wait).unwrap_or_else(|e| e.into_inner());
                pending = guard;
            }
            *pending = false;
        }
    });
}

fn update() {
    let all = top_windows();
    let bars: Vec<R> = all.iter().filter_map(|h| bar_rect(*h)).collect();
    raise_dock(&all);
    for m in monitors() {
        let (screen, now) = monitor_at(m);
        let want = work_area(screen, &bars);
        if want == now || want.w < 1.0 {
            continue;
        }
        let mut r = RECT { left: want.x as i32, top: want.y as i32, right: want.right() as i32, bottom: want.bottom() as i32 };
        unsafe {
            // Avoid SPIF_SENDCHANGE's synchronous broadcast stall; SendNotifyMessageW is async cross-process,
            // and directly posting to orbit-wm guarantees immediate re-tiling on workspace switches.
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut r as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(SPI_SETWORKAREA.0 as usize), LPARAM(0));
            super::tiling::notify_work_area();
        }
        refit(&all, m, want);
    }
}

/// Maximised windows keep their size when the work area changes, so they are resized here.
fn refit(all: &[HWND], m: HMONITOR, work: R) {
    for &h in all {
        unsafe {
            if !IsWindowVisible(h).as_bool() || !maximised(h) || MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != m {
                continue;
            }
            // A maximised window hides its resize border just outside the work area.
            let over = (GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER)) as f64;
            let r = work.inset(-over);
            let how = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
            let _ = SetWindowPos(h, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, how);
        }
    }
}

fn top_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        (*(l.0 as *mut Vec<HWND>)).push(h);
        TRUE
    }
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
    }
    all
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        (*(l.0 as *mut Vec<HMONITOR>)).push(m);
        TRUE
    }
    let mut all: Vec<HMONITOR> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut all as *mut _ as isize));
    }
    all
}

/// The PowerToys Dock steps back for full-screen programs and does not always return.
fn is_dock(h: HWND) -> bool {
    let mut name = [0u16; 16];
    let n = unsafe { InternalGetWindowText(h, &mut name) };
    from_wide(&name[..n.max(0) as usize]) == "PowerDock"
}

fn on_top(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// Puts the Dock back above other windows, unless something fills its whole screen: a game, a
/// video or the map.
fn raise_dock(all: &[HWND]) {
    if full_screen_in_front() {
        return;
    }
    let Some(&dock) = all.iter().find(|h| is_dock(**h) && !on_top(**h) && bar_rect(**h).is_some()) else { return };
    let screen = monitor_rects(dock).0;
    let fills = |h: HWND| unsafe {
        IsWindowVisible(h).as_bool() && !maximised(h) && outer_rect(h).is_some_and(|r| r.w >= screen.w && r.h >= screen.h && r.intersects(&screen))
    };
    let front = unsafe { GetForegroundWindow() };
    let ours = |h: HWND| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) == 0 || pid == GetCurrentProcessId() }
    };
    if !fills(front) && !all.iter().any(|h| ours(*h) && fills(*h)) {
        let _ = unsafe { SetWindowPos(dock, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
    }
}

/// The rect of a window that behaves like a docked bar.
fn bar_rect(h: HWND) -> Option<R> {
    unsafe {
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, &mut class);
        let is_tray = matches!(&*from_wide(&class[..n.max(0) as usize]), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd");
        if is_tray && taskbar::hiding() {
            return None; // about to be hidden again
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        // Count a taskbar whose async SW_SHOWNA is in flight on Workspace 1 so work area restores immediately.
        let shown = IsWindowVisible(h).as_bool() || (is_tray && taskbar::ws1_active() && !taskbar::hiding());
        if !shown || !(ex.contains(WS_EX_TOPMOST) || is_dock(h) || is_tray) || ex.contains(WS_EX_TRANSPARENT) {
            return None;
        }
        let (mut pid, mut cloaked) = (0, 0u32);
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        if pid == GetCurrentProcessId() || cloaked != 0 {
            return None;
        }
        let r = outer_rect(h)?;
        edge(monitor_rects(h).0, r).map(|_| r)
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Edge {
    Left,
    Top,
    Right,
    Bottom,
}

/// The screen edge a rect is docked to: a strip along nearly all of it, neither a hair line
/// nor a sizeable part of the screen.
fn edge(s: R, r: R) -> Option<Edge> {
    let strip = |thick: f64, of: f64| (12.0..=of / 5.0).contains(&thick);
    let near = |a: f64, b: f64| (a - b).abs() <= 1.0;
    if r.w >= s.w * 0.9 && strip(r.h, s.h) {
        return if near(r.y, s.y) { Some(Edge::Top) } else { near(r.bottom(), s.bottom()).then_some(Edge::Bottom) };
    }
    if r.h >= s.h * 0.9 && strip(r.w, s.w) {
        return if near(r.x, s.x) { Some(Edge::Left) } else { near(r.right(), s.right()).then_some(Edge::Right) };
    }
    None
}

/// What is left of a screen once bars have their space.
fn work_area(s: R, bars: &[R]) -> R {
    let (mut l, mut t, mut r, mut b) = (s.x, s.y, s.right(), s.bottom());
    for bar in bars {
        match edge(s, *bar).filter(|_| s.intersects(bar)) {
            Some(Edge::Left) => l = l.max(bar.right()),
            Some(Edge::Top) => t = t.max(bar.bottom()),
            Some(Edge::Right) => r = r.min(bar.x),
            Some(Edge::Bottom) => b = b.min(bar.y),
            None => {}
        }
    }
    R::new(l, t, r - l, b - t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: R = R { x: 0.0, y: 0.0, w: 2560.0, h: 1440.0 };

    #[test]
    fn bars_take_their_edge() {
        let dock = R::new(0.0, 0.0, 2560.0, 24.0);
        assert_eq!(work_area(S, &[dock]), R::new(0.0, 24.0, 2560.0, 1416.0));
        let side = R::new(2500.0, 24.0, 60.0, 1416.0);
        assert_eq!(work_area(S, &[dock, side]), R::new(0.0, 24.0, 2500.0, 1416.0));
        // Second monitor to the right keeps its own edges.
        let other = R::new(2560.0, 0.0, 1920.0, 1080.0);
        assert_eq!(work_area(other, &[dock, side]), other);
    }

    /// Run by hand while Explorer is up: its own answer must match ours.
    #[test]
    #[ignore = "needs a desktop with Explorer"]
    fn agrees_with_explorer() {
        use windows::Win32::UI::HiDpi::*;
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let bars: Vec<R> = top_windows().into_iter().filter_map(bar_rect).collect();
        for m in monitors() {
            let (screen, work) = monitor_at(m);
            println!("screen {screen:?}\nbars {bars:?}\nExplorer says {work:?}");
            assert_eq!(work_area(screen, &bars), work);
        }
    }

    #[test]
    fn other_topmost_windows_are_not_bars() {
        for r in [
            R::new(0.0, 0.0, 2560.0, 1440.0),   // full screen
            R::new(15.0, 0.0, 2560.0, 4.0),     // touch edge strip
            R::new(880.0, 315.0, 800.0, 480.0), // a palette
            R::new(0.0, 500.0, 2560.0, 60.0),   // floating in the middle
        ] {
            assert_eq!(work_area(S, &[r]), S, "{r:?}");
        }
    }
}
