//! orbit-wm, the tiling window manager. A program of its own that is installed next to us; we only start and end it.
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, NORMAL_PRIORITY_CLASS, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetForegroundWindow, GetPropW, GetWindowThreadProcessId, PostMessageW,
    SendMessageTimeoutW, SMTO_ABORTIFHUNG, SPI_SETWORKAREA, WM_APP, WM_CLOSE, WM_COPYDATA, WM_SETTINGCHANGE,
};

use super::wide;

static LOCK: Mutex<()> = Mutex::new(());
/// Keys swallowed by the elevated listener on behalf of `orbit-wm` (so their release is swallowed too).
static WM_TAKEN: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];
/// Matches `orbit-wm/src/sys/shell.rs::LINE`.
const LINE: usize = 0x4F57_4D31;
/// Matches `orbit-wm/src/sys/hook.rs::WM_KEY`.
const WM_KEY: u32 = WM_APP + 1;
const MENU_CONF: &str = "orbitwm-menu.conf";
const MENU_HEAD: &str = "# What was chosen in the window menu of orbit-wm. It is read after orbitwm.conf, and counts for more.\n";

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

/// Whether orbit-wm is active and currently showing Workspace 1 (`None` if stopped or paused).
pub fn on_workspace1() -> Option<bool> {
    let w = window()?;
    match unsafe { GetPropW(w, w!("OrbitWmOn1")).0 as usize } {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// Sends an i3/orbit-wm command line to the running window manager via `WM_COPYDATA`.
pub fn send(line: &str) -> bool {
    let Some(to) = window() else { return false };
    let text = wide(line);
    let data = COPYDATASTRUCT { dwData: LINE, cbData: (text.0.len() * 2) as u32, lpData: text.0.as_ptr() as _ };
    let mut answer = 0usize;
    unsafe {
        let _ = SendMessageTimeoutW(to, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 400, Some(&mut answer));
    }
    answer == 1
}

/// Switches orbit-wm to Workspace 1 if it is currently on another workspace.
pub fn go_workspace1() {
    if on_workspace1() == Some(false) {
        send("workspace 1");
    }
}

/// Directly notifies `orbit-wm` that the monitor work area changed (avoids broadcast drop/delay).
pub fn notify_work_area() {
    if let Some(wm) = window() {
        let _ = unsafe { PostMessageW(wm, WM_SETTINGCHANGE, WPARAM(SPI_SETWORKAREA.0 as usize), LPARAM(0)) };
    }
}

/// True if `orbit-wm` is tracking this elevated/admin window on Desktop Workspace 1 (published on `OrbitWm`).
pub fn is_admin_on_ws1(hwnd: HWND) -> bool {
    let Some(wm) = window() else { return false };
    let prop = wide(&format!("OrbitWmAdmin.{}", hwnd.0 as usize));
    unsafe { !GetPropW(wm, prop.p()).is_invalid() }
}

/// Called from the elevated key listener (`winorbit-keys`) so `orbit-wm` shortcuts (e.g. `Win+1..9`)
/// still work when an elevated/admin window has focus and Windows UIPI blocks `orbit-wm`'s own hook.
pub fn forward_key(down: bool, vk: u16) -> bool {
    let Some(taken) = WM_TAKEN.get(vk as usize) else { return false };
    if !down {
        return taken.swap(false, Relaxed);
    }
    let mods = wm_mods();
    if mods == 0 {
        return false;
    }
    let Some(wm) = window() else { return false };
    let prop = wide(&format!("OrbitWm.{mods}.{vk}"));
    let id = unsafe { GetPropW(wm, prop.p()).0 as usize };
    if id == 0 || !foreground_elevated() {
        return false;
    }
    if taken.swap(true, Relaxed) {
        return true;
    }
    if mods & (1 | 8) != 0 {
        super::hook::nudge();
    }
    unsafe {
        let _ = AllowSetForegroundWindow(u32::MAX);
        let _ = PostMessageW(wm, WM_KEY, WPARAM(id - 1), LPARAM(0));
    }
    true
}

/// Modifier bitmask matching `orbit-wm/src/core/keys.rs` (`ALT=1, CTRL=2, SHIFT=4, WIN=8`).
fn wm_mods() -> u8 {
    let held = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } < 0;
    let ctrl = held(VK_LCONTROL.0) || held(VK_RCONTROL.0);
    let alt_gr = held(VK_RMENU.0) && held(VK_LCONTROL.0);
    let bit = |on: bool, b: u8| if on { b } else { 0 };
    bit(held(VK_LMENU.0) || (held(VK_RMENU.0) && !alt_gr), 1)
        | bit(ctrl && !alt_gr, 2)
        | bit(held(VK_LSHIFT.0) || held(VK_RSHIFT.0), 4)
        | bit(held(VK_LWIN.0) || held(VK_RWIN.0), 8)
}

/// True if the current foreground window belongs to an elevated (or protected) process where UIPI hides keys from `orbit-wm`.
fn foreground_elevated() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return true; // protected/SYSTEM window: UIPI blocks orbit-wm's hook too
        };
        let mut tok = HANDLE::default();
        let mut elevated = false;
        if OpenProcessToken(proc, TOKEN_QUERY, &mut tok).is_ok() {
            let mut info = TOKEN_ELEVATION::default();
            let mut len = 0u32;
            if GetTokenInformation(tok, TokenElevation, Some(&mut info as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok() {
                elevated = info.TokenIsElevated != 0;
            }
            let _ = CloseHandle(tok);
        }
        let _ = CloseHandle(proc);
        elevated
    }
}

/// Writes `desktop_workspace_1 yes|no` into `orbitwm-menu.conf` and reloads orbit-wm if running.
pub fn set_desktop_workspace1(on: bool) -> Result<(), String> {
    let path = crate::sys::shell::app_data().join(MENU_CONF);
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let next = with_desktop_workspace1(&old, on);
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, next).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| e.to_string())?;
    if running() {
        send("reload");
    }
    Ok(())
}

/// Updates `desktop_workspace_1` in `orbitwm-menu.conf`, preserving every other user/menu line.
fn with_desktop_workspace1(text: &str, on: bool) -> String {
    let others = text.lines().filter(|l| !l.trim_start().starts_with("desktop_workspace_1") && !l.starts_with('#') && !l.trim().is_empty());
    let mut out: String = std::iter::once(MENU_HEAD.trim_end()).chain(others).map(|l| format!("{l}\n")).collect();
    out.push_str(if on { "desktop_workspace_1 yes\n" } else { "desktop_workspace_1 no\n" });
    out
}

/// Its shortcuts, gaps and colours. It writes the file when it first starts.
pub fn config() -> Option<PathBuf> {
    Some(crate::sys::shell::app_data().join("orbitwm.conf")).filter(|p| p.is_file())
}

/// Blocking, until it has done so.
pub fn set(on: bool) -> Result<String, String> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if on == running() {
        return Ok(String::new());
    }
    let mut child = if on {
        let exe = exe().ok_or("Tiling is not installed. Install WinOrbit again")?;
        // Never pass winorbit's sign-in HIGH_PRIORITY_CLASS on to orbit-wm or the apps it launches.
        Some(Command::new(exe).creation_flags(NORMAL_PRIORITY_CLASS.0).spawn().map_err(|e| e.to_string())?)
    } else {
        if let Some(w) = window() {
            // it puts all windows back before it ends
            unsafe { PostMessageW(w, WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(|e| e.message())?;
        }
        None
    };
    let begun = Instant::now();
    while running() != on {
        if let Some(c) = child.as_mut() {
            if c.try_wait().ok().flatten().is_some() && !running() {
                return Err("Tiling did not start, see wm.log".into());
            }
        }
        if begun.elapsed() > Duration::from_secs(4) {
            return Err(if on { "Tiling did not start, see wm.log" } else { "Tiling did not end" }.into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if on {
        notify_work_area();
    }
    Ok(if on { "Windows are tiled. Win+Shift+P pauses it" } else { "Windows are back where they were" }.into())
}

#[cfg(test)]
mod tests {
    use super::with_desktop_workspace1;

    #[test]
    fn desktop_workspace1_updates_in_place_without_clobbering_other_rules() {
        let existing = "# comment\nassign [exe=\"^zen.exe$\"] \"2\"\ndesktop_workspace_1 no\nignore [exe=\"^obs64.exe$\"] yes\n";
        let on = with_desktop_workspace1(existing, true);
        assert!(on.contains("assign [exe=\"^zen.exe$\"] \"2\"\n"));
        assert!(on.contains("ignore [exe=\"^obs64.exe$\"] yes\n"));
        assert!(on.contains("desktop_workspace_1 yes\n"));
        assert!(!on.contains("desktop_workspace_1 no"));
        let off = with_desktop_workspace1(&on, false);
        assert!(off.contains("desktop_workspace_1 no\n") && !off.contains("desktop_workspace_1 yes"));
    }
}
