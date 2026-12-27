//! orbit-wm, the tiling window manager. A program of its own that is installed next to us; we only start and end it.
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

fn exe() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name("orbit-wm.exe")).filter(|p| p.is_file())
}

fn window() -> Option<HWND> {
    unsafe { FindWindowW(w!("OrbitWm"), None).ok() }
}

/// Also true for one that was started by hand.
pub fn running() -> bool {
    window().is_some()
}

/// Its shortcuts, gaps and colours. It writes the file when it first starts.
pub fn config() -> Option<PathBuf> {
    Some(crate::sys::shell::app_data().join("orbitwm.conf")).filter(|p| p.is_file())
}

/// Blocking, until it has done so.
pub fn set(on: bool) -> Result<String, String> {
    if on == running() {
        return Ok(String::new());
    }
    if on {
        let exe = exe().ok_or("Tiling is not installed. Install WinOrbit again")?;
        Command::new(exe).spawn().map_err(|e| e.to_string())?;
    } else if let Some(w) = window() {
        // it puts all windows back before it ends
        unsafe { PostMessageW(w, WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(|e| e.message())?;
    }
    let begun = Instant::now();
    while running() != on {
        if begun.elapsed() > Duration::from_secs(4) {
            return Err(if on { "Tiling did not start, see wm.log" } else { "Tiling did not end" }.into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(if on { "Windows are tiled. Win+Shift+P pauses it" } else { "Windows are back where they were" }.into())
}
