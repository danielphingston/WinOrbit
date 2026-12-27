//! WinRust's bar, when it runs next to the map. Its panels and tools work without the bar being
//! on the screen, so the map opens them.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

use orbit_core::command::Panel;

static BAR_SHOWN_CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

// As in the bar's orbit.rs.
const ASK: u32 = WM_APP + 0x2F91;
const BRING: usize = 6;
const SHOW_BAR: usize = 20;
const HIDE_BAR: usize = 21;

fn bar() -> Option<HWND> {
    unsafe { FindWindowW(w!("topbar"), None).ok() }
}

pub fn running() -> bool {
    bar().is_some()
}

pub fn open(panel: Panel, tray: Option<(i32, i32)>) -> Result<(), String> {
    let what = match panel {
        Panel::QuickSettings => 0,
        Panel::Notifications => 1,
        Panel::Tray => 2,
        Panel::Sound => return Err("The map has its own menu for the sound".into()),
        Panel::BarSettings => 3,
        Panel::Record => 4,
        Panel::Snip => 5,
    };
    let at = tray.filter(|_| panel == Panel::Tray).map_or(0, |(x, y)| (x as u16 as u32 | (y as u16 as u32) << 16) as i32);
    let bar = bar().ok_or("WinRust's bar is not running")?;
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        PostMessageW(bar, ASK, WPARAM(what), LPARAM(at as isize)).map_err(|_| "WinRust's bar is older than WinOrbit. Install both again".into())
    }
}

/// Asks the bar, which runs as administrator, to give a window the foreground.
pub fn bring(win: HWND) -> bool {
    bar().is_some_and(|bar| unsafe { PostMessageW(bar, ASK, WPARAM(BRING), LPARAM(win.0 as isize)).is_ok() })
}

/// Whether the bar stays on the screen while the map runs (cached briefly so 25 Hz leaving refreshes avoid disk I/O).
pub fn bar_shown() -> bool {
    let mut cache = BAR_SHOWN_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, val)) = *cache {
        if at.elapsed() < Duration::from_millis(500) {
            return val;
        }
    }
    let file = crate::sys::shell::app_data().with_file_name("topbar-bar-with-orbit.txt");
    let val = std::fs::read_to_string(file).is_ok_and(|s| s.trim() == "1");
    *cache = Some((Instant::now(), val));
    val
}

pub fn show_bar(on: bool) {
    let Some(bar) = bar() else { return };
    let what = if on { SHOW_BAR } else { HIDE_BAR };
    // Waits, so that the options show the new state.
    unsafe { SendMessageTimeoutW(bar, ASK, WPARAM(what), LPARAM(0), SMTO_ABORTIFHUNG, 500, None) };
    *BAR_SHOWN_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
