//! Alt+Tab over administrator windows.
//!
//! Windows hides keystrokes in elevated windows from normal programs. Instead of running the
//! whole map as administrator, which would hand those rights to everything it launches, a copy
//! of this program does nothing but listen for the gestures with elevated rights and passes
//! them on. It also brings the window picked on the map to the front, and closes one, where
//! an administrator window refuses that to normal programs. A scheduled task starts it without
//! a prompt. The copy sits in Program Files, where no normal program can swap it for something
//! else.
use std::path::PathBuf;
use std::{env, fs};

use windows::core::{w, BSTR, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::TaskScheduler::{ITaskFolder, ITaskService, TaskScheduler, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN};
use windows::Win32::System::Threading::{
    CreateMutexW, GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, INFINITE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::*;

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
    unsafe { task_root()?.GetTask(&BSTR::from(TASK)).and_then(|t| t.Run(&VARIANT::default())) }
        .map(|_| ())
        .map_err(|_| "The key listener could not start. Turn admin windows off and on again".into())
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
    super::shell::program_files().join("WinOrbit")
}

fn listener() -> PathBuf {
    folder().join("winorbit-keys.exe")
}

fn task_root() -> Result<ITaskFolder, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let v = VARIANT::default();
        s.Connect(&v, &v, &v, &v).map_err(|e| e.to_string())?;
        s.GetFolder(&BSTR::from("\\")).map_err(|e| e.to_string())
    }
}

fn task_stop() {
    if let Ok(root) = task_root() {
        let _ = unsafe { root.GetTask(&BSTR::from(TASK)).and_then(|t| t.Stop(0)) };
    }
}

/// Runs elevated, for `user` (a name or a SID).
pub fn install(user: &str) -> Result<(), String> {
    task_stop();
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
    let xml = task(user, &exe.to_string_lossy());
    let v = VARIANT::default();
    let made = task_root().and_then(|root| {
        unsafe { root.RegisterTask(&BSTR::from(TASK), &BSTR::from(xml), TASK_CREATE_OR_UPDATE.0, &v, &v, TASK_LOGON_INTERACTIVE_TOKEN, &v) }
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    if made.is_err() {
        let _ = fs::remove_file(&exe);
    }
    made
}

pub fn remove() -> Result<(), String> {
    task_stop();
    // The task may be gone already. What counts is that it does not stay.
    if let Ok(root) = task_root() {
        let name = BSTR::from(TASK);
        if let Err(e) = unsafe { root.DeleteTask(&name, 0) } {
            if unsafe { root.GetTask(&name) }.is_ok() { return Err(e.to_string()); }
        }
    }
    let exe = listener();
    // It may need a moment to end and let go of its file.
    for _ in 0..10 {
        if !exe.is_file() || fs::remove_file(&exe).is_ok() { break; }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    if exe.is_file() { return Err(format!("{} is still in use", exe.display())); }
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

const DESK: PCWSTR = w!("WinOrbitKeys");
/// lParam: a window. wParam: [`BRING`] or [`CLOSE`]. All that the map can ask of the listener.
const WM_DO: u32 = WM_APP + 1;
const BRING: usize = 0;
const CLOSE: usize = 1;

/// Asks the listener to bring a window to the front, which an administrator window in front
/// refuses to us. False if it is not running.
pub fn bring(win: HWND) -> bool {
    ask(BRING, win)
}

/// The same for closing an administrator window.
pub fn close(win: HWND) -> bool {
    ask(CLOSE, win)
}

fn ask(what: usize, win: HWND) -> bool {
    unsafe {
        let desk = FindWindowExW(HWND_MESSAGE, None, DESK, None);
        desk.is_ok_and(|d| !d.is_invalid() && PostMessageW(d, WM_DO, WPARAM(what), LPARAM(win.0 as isize)).is_ok())
    }
}

/// Any program can ask, also for windows it could not touch itself. So a window is closed only from the map, and brought to the
/// front only while the map is seen. The map itself always: it asks when an administrator window has not let it come forward.
fn allowed(what: usize, is_map: bool, seen: bool, front: bool) -> bool {
    match what {
        BRING => is_map || seen,
        CLOSE => front,
        _ => false,
    }
}

/// Whether the window is that of our own `winorbit.exe`, not one that only has the same class.
unsafe fn is_our_map(map: HWND) -> bool {
    let Ok(expected) = env::current_exe().map(|p| p.with_file_name("winorbit.exe")) else { return false };
    if !expected.is_file() {
        return false; // fail closed: never trust an unverified caller across the elevation boundary
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(map, Some(&mut pid));
    let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
    let _ = CloseHandle(p);
    ok && String::from_utf16_lossy(&buf[..n as usize]).eq_ignore_ascii_case(&expected.to_string_lossy())
}

/// The window that takes [`WM_DO`].
unsafe fn desk() -> Result<HWND, String> {
    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m == WM_DO {
            let win = HWND(l.0 as _);
            let map = FindWindowW(crate::host::CLASS, None).ok().filter(|m| !m.is_invalid() && is_our_map(*m));
            let may = map.is_some_and(|m| allowed(w.0, m == win, IsWindowVisible(m).as_bool(), m == GetForegroundWindow()));
            match w.0 {
                _ if !may || !IsWindow(win).as_bool() => {}
                BRING => {
                    if IsIconic(win).as_bool() {
                        let _ = ShowWindowAsync(win, SW_RESTORE);
                    }
                    super::windows::take(win, true);
                }
                CLOSE => {
                    let _ = PostMessageW(win, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
    let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: DESK, ..Default::default() };
    RegisterClassW(&class);
    let h = CreateWindowExW(WINDOW_EX_STYLE(0), DESK, None, WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, None, None);
    let h = h.map_err(|e| e.message())?;
    ChangeWindowMessageFilterEx(h, WM_DO, MSGFLT_ALLOW, None).map_err(|e| e.message())?;
    Ok(h)
}

/// The listener itself. Ends by itself once the map is gone.
pub fn listen(class: PCWSTR) -> Result<(), String> {
    unsafe {
        let _one = CreateMutexW(None, false, w!("WinOrbitKeys")).map_err(|e| e.message())?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let map = || FindWindowW(class, None).ok().filter(|h| !h.is_invalid());
        let Some(first) = (0..10).find_map(|i| {
            if i > 0 { std::thread::sleep(std::time::Duration::from_millis(500)); }
            map()
        }) else { return Ok(()) };
        let is = |h: HWND, name| GetPropW(h, name).0 as usize == 1;
        let wants = |h| Wanted { alt_tab: is(h, ALT_TAB), win: is(h, WIN), win_tab: is(h, WIN_TAB) };
        hook::install(first, wants(first));
        hook::hand_over_focus();
        let desk = desk()?;
        SetTimer(desk, 1, 1000, None);
        let mut missing = 0;
        let mut m = MSG::default();
        while missing < 5 && GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message != WM_TIMER {
                DispatchMessageW(&m);
                continue;
            }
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
    fn the_map_can_come_over_an_administrator_window() {
        use super::{allowed, BRING, CLOSE};
        assert!(allowed(BRING, true, false, false) && allowed(BRING, false, true, false));
        assert!(!allowed(BRING, false, false, false) && !allowed(CLOSE, false, true, false) && allowed(CLOSE, false, true, true));
        assert!(!allowed(7, true, true, true));
    }

    #[test]
    fn task_escapes_its_values() {
        let t = super::task(r"PC\a&b", r"C:\x\<y>.exe");
        assert!(t.contains(r"PC\a&amp;b") && t.contains("&lt;y&gt;") && t.contains("PT0S"));
    }
}
