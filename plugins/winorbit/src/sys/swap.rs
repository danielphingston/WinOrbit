//! Replacing Explorer as the shell, and always being able to bring it back.
use std::process::Command;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use serde_json::{json, Value};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetShellWindow, GetWindowThreadProcessId, PostMessageW, WM_USER};

use crate::store;

use super::shell::{app_data, hidden, mark_startup_done, set_user_shell, user_shell};

fn taskbar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok().filter(|h| !h.is_invalid()) }
}

pub fn explorer_running() -> bool {
    taskbar().is_some()
}

fn wait(limit: Duration, done: impl Fn() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < limit {
        if done() {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    done()
}

/// Asks Explorer's shell to exit the way its own "Exit Explorer" command does, so it saves
/// state and is not restarted by Winlogon.
///
/// That only takes the taskbar away. The process often lingers and keeps the session's shell
/// service, on which `ShellAppRuntime` and any later Explorer then hang. So it gets a moment
/// to finish and is ended after that.
pub fn stop_explorer() {
    let Some(bar) = taskbar() else { return };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(bar, Some(&mut pid)) };
    // Otherwise the Explorer that comes back later starts every sign-in program again.
    mark_startup_done();
    unsafe {
        let _ = PostMessageW(bar, WM_USER + 436, WPARAM(0), LPARAM(0));
    }
    wait(Duration::from_secs(4), || !explorer_running());
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) else { return };
        if WaitForSingleObject(p, 1500) != WAIT_OBJECT_0 {
            // Winlogon starts the shell again after a crash, but not after exit code 1.
            let _ = TerminateProcess(p, 1);
            WaitForSingleObject(p, 3000);
        }
        let _ = CloseHandle(p);
    }
}

/// Starts the app host again if it has gone while Explorer is still away.
pub fn keep_app_host() {
    if !explorer_running() && !has_shell() {
        store::log(&format!("watchdog: {RUNTIME} was gone; {}", start_app_host()));
    }
}

const RUNTIME: &str = "ShellAppRuntime.exe";

fn has_shell() -> bool {
    unsafe { !GetShellWindow().is_invalid() }
}

/// Starts the Windows component that hosts Store apps and Settings when Explorer does not.
/// Without it they fail with "Class not registered". Returns a line for the log.
pub fn start_app_host() -> String {
    // It only takes over once Explorer has let go of the desktop.
    wait(Duration::from_secs(4), || !has_shell());
    let exe = env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), std::path::PathBuf::from).join("System32").join(RUNTIME);
    if !exe.is_file() {
        return format!("{RUNTIME} is not part of this Windows version, so Store apps and Settings need Explorer");
    }
    match Command::new(&exe).spawn() {
        Ok(_) if wait(Duration::from_secs(8), has_shell) => format!("{RUNTIME} is up"),
        Ok(_) => format!("{RUNTIME} started but did not take over the shell"),
        Err(e) => format!("{RUNTIME} did not start: {e}"),
    }
}

/// Starts Explorer as the shell. While a custom shell is registered Explorer only opens a
/// folder window, so the override is lifted until the taskbar is up.
pub fn start_explorer() -> bool {
    if explorer_running() {
        return true;
    }
    // Explorer does not become the shell while something else is.
    let _ = hidden("taskkill").args(["/F", "/IM", RUNTIME]).output();
    wait(Duration::from_secs(3), || !has_shell());
    let custom = user_shell();
    if custom.is_some() {
        let _ = set_user_shell(None);
    }
    let _ = Command::new("explorer.exe").spawn();
    let up = wait(Duration::from_secs(12), explorer_running);
    if let Some(s) = custom {
        let _ = set_user_shell(Some(&s));
    }
    up
}

pub fn install() -> Result<String, String> {
    let dog = env::current_exe().map_err(|e| e.to_string())?.with_file_name("orbital-watchdog.exe");
    if !dog.is_file() {
        return Err(format!("{} is missing; build both binaries first", dog.display()));
    }
    let dog = dog.to_string_lossy().into_owned();
    let previous = user_shell();
    let backup = app_data().join("shell_backup.json");
    // Installing twice must not record ourselves as the shell to go back to.
    if !previous.as_deref().is_some_and(|p| p.contains("orbital-watchdog")) {
        fs::create_dir_all(app_data()).map_err(|e| e.to_string())?;
        let data = json!({ "previous_hkcu_shell": previous, "installed_watchdog_path": dog });
        fs::write(&backup, data.to_string()).map_err(|e| e.to_string())?;
    }
    set_user_shell(Some(&format!("\"{dog}\"")))?;
    Ok("WinOrbit is now your shell from the next sign-in. Undo with: winorbit --uninstall-shell".into())
}

pub fn uninstall() -> Result<String, String> {
    let previous = fs::read_to_string(app_data().join("shell_backup.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["previous_hkcu_shell"].as_str().map(str::to_string))
        .filter(|p| !p.contains("orbital-watchdog"));
    set_user_shell(previous.as_deref())?;
    start_explorer();
    Ok("Explorer is your shell again".into())
}
