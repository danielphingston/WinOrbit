//! Alt+Tab over administrator windows.
//!
//! Windows hides keystrokes in elevated windows from normal programs. Instead of running the
//! whole map as administrator, which would hand those rights to everything it launches, a copy
//! of this program does nothing but listen for the gestures with elevated rights and passes
//! them on. A scheduled task starts it without a prompt. The copy sits in Program Files, where
//! no normal program can swap it for something else.
use std::path::PathBuf;
use std::{env, fs};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND};
use windows::Win32::System::Threading::{CreateMutexW, GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::shell::hidden;
use super::hook::{self, Wanted};
use super::wide;

const TASK: &str = "WinOrbit keys";
const ALT_TAB: PCWSTR = w!("WinOrbitAltTab");
const WIN: PCWSTR = w!("WinOrbitWin");
const WIN_TAB: PCWSTR = w!("WinOrbitWinTab");

/// Tells the listener which gestures the map wants. Properties can be read across the
/// elevation boundary, so this needs no channel that could be abused.
pub fn publish(map: HWND, wanted: Wanted) {
    unsafe {
        for (name, on) in [(ALT_TAB, wanted.alt_tab), (WIN, wanted.win), (WIN_TAB, wanted.win_tab)] {
            let _ = SetPropW(map, name, HANDLE(if on { 1 } else { 2 } as _));
        }
    }
}

/// The listener is there. This is the setting itself: WinRust's installer turns it on with the map.
pub fn installed() -> bool {
    listener().is_file()
}

/// Starts the listener if it is installed. Blocking.
pub fn start() -> Result<(), String> {
    let out = hidden("schtasks").args(["/run", "/tn", TASK]).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err("The key listener could not start. Turn admin windows off and on again".into()) }
}

/// Installs or removes the listener after asking for administrator rights. Blocking.
pub fn set_up(on: bool) -> Result<String, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let user = format!("{}\\{}", env::var("USERDOMAIN").unwrap_or_default(), env::var("USERNAME").unwrap_or_default());
    let (file, verb) = (wide(&exe.to_string_lossy()), w!("runas"));
    let args = wide(&if on { format!("--install-keys \"{user}\"") } else { "--remove-keys".into() });
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb,
        lpFile: file.p(),
        lpParameters: args.p(),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let mut code = 1;
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| "Nothing changed: administrator approval was declined".to_string())?;
        WaitForSingleObject(info.hProcess, INFINITE);
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
    }
    if code != 0 {
        return Err("Could not change admin window support, see winorbit.log".into());
    }
    if on {
        start()?;
    }
    Ok(if on { "Alt+Tab now works over administrator windows" } else { "Admin window support removed" }.into())
}

fn folder() -> PathBuf {
    env::var_os("ProgramFiles").map_or_else(|| r"C:\Program Files".into(), PathBuf::from).join("WinOrbit")
}

fn listener() -> PathBuf {
    folder().join("winorbit-keys.exe")
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    let out = hidden("schtasks").args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Runs elevated, for `user` (a name or a SID).
pub fn install(user: &str) -> Result<(), String> {
    let _ = schtasks(&["/end", "/tn", TASK]);
    let dir = folder();
    let exe = listener();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // The old one may need a moment to let go of its file.
    let from = env::current_exe().map_err(|e| e.to_string())?;
    let copy = || fs::copy(&from, &exe).map_err(|e| format!("{}: {e}", exe.display()));
    copy().or_else(|_| {
        std::thread::sleep(std::time::Duration::from_secs(1));
        copy()
    })?;
    let xml = dir.join("task.xml");
    let utf16: Vec<u8> = [0xFEFF].into_iter().chain(task(user, &exe.to_string_lossy()).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    fs::write(&xml, utf16).map_err(|e| e.to_string())?;
    let made = schtasks(&["/create", "/f", "/tn", TASK, "/xml", &xml.to_string_lossy()]);
    let _ = fs::remove_file(&xml);
    if made.is_err() {
        let _ = fs::remove_file(&exe);
    }
    made
}

pub fn remove() -> Result<(), String> {
    let _ = schtasks(&["/end", "/tn", TASK]);
    schtasks(&["/delete", "/f", "/tn", TASK])?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    let _ = fs::remove_file(listener());
    let _ = fs::remove_dir(folder()); // only if nothing else is in it
    Ok(())
}

/// No trigger, so it runs only when the map asks. The defaults would stop it after three days
/// and refuse to start it on battery.
fn task(user: &str, exe: &str) -> String {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Lets WinOrbit see Alt+Tab while an administrator window is in front.</Description></RegistrationInfo>
  <Principals><Principal id="Author"><UserId>{}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command><Arguments>--keys</Arguments></Exec></Actions>
</Task>"#,
        safe(user),
        safe(exe)
    )
}

/// The listener itself. Ends by itself once the map is gone.
pub fn listen(class: PCWSTR) -> Result<(), String> {
    unsafe {
        let _one = CreateMutexW(None, false, w!("WinOrbitKeys")).map_err(|e| e.message())?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let map = || FindWindowW(class, None).ok().filter(|h| !h.is_invalid());
        let Some(first) = map() else { return Ok(()) };
        let is = |h: HWND, name| GetPropW(h, name).0 as usize == 1;
        let wants = |h| Wanted { alt_tab: is(h, ALT_TAB), win: is(h, WIN), win_tab: is(h, WIN_TAB) };
        hook::install(first, wants(first));
        hook::hand_over_focus();
        let mut missing = 0;
        while missing < 5 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            match map() {
                Some(h) => {
                    missing = 0;
                    hook::retarget(h, wants(h));
                }
                None => missing += 1,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn task_escapes_its_values() {
        let t = super::task(r"PC\a&b", r"C:\x\<y>.exe");
        assert!(t.contains(r"PC\a&amp;b") && t.contains("&lt;y&gt;") && t.contains("PT0S"));
    }
}
