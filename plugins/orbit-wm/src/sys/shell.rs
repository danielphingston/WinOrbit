//! Starting programs, and the line of text other programs can send us.
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use orbit_wm::core::command::{Command, parse_line};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;

/// Marks our text among other WM_COPYDATA messages.
pub const LINE: usize = 0x4F57_4D31;
const MAX_LAUNCHERS: usize = 16;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// The program and its arguments.
fn split(line: &str) -> (&str, &str) {
    let line = line.trim();
    if let Some((file, args)) = line.strip_prefix('"').and_then(|l| l.split_once('"')) {
        return (file, args.trim());
    }
    // Avoid splitting an unquoted path with spaces (e.g. C:\Program Files\...\app.exe) into C:\Program (CWE-428).
    if line.as_bytes().get(1) == Some(&b':') || line.starts_with(r"\\") {
        let bytes = line.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if b.is_ascii_whitespace() && Path::new(&line[..i]).is_file() {
                return (&line[..i], line[i..].trim());
            }
        }
        if Path::new(line).exists() {
            return (line, "");
        }
    }
    line.split_once(char::is_whitespace).map_or((line, ""), |(f, a)| (f, a.trim()))
}

struct ActiveGuard;
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Relaxed);
    }
}

/// Starts a program, or opens a file, folder or address. On a thread of its own, as Windows can take its time.
pub fn start(line: &str) {
    if ACTIVE.fetch_add(1, Relaxed) >= MAX_LAUNCHERS {
        ACTIVE.fetch_sub(1, Relaxed);
        crate::log(&format!("too many programs starting at once, skipped: {line}"));
        return;
    }
    let line = line.to_string();
    std::thread::spawn(move || {
        let _guard = ActiveGuard;
        let hr = unsafe { CoInitializeEx(null_mut(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) };
        let (file, args) = split(&line);
        let (f, a) = (wide(file), wide(args));
        let r = unsafe { ShellExecuteW(null_mut(), null(), f.as_ptr(), a.as_ptr(), null(), SW_SHOWNORMAL) };
        if r as isize <= 32 {
            crate::log(&format!("could not start {line} ({})", r as isize));
        }
        if hr >= 0 {
            unsafe { CoUninitialize() };
        }
    });
}

/// Only shortcuts may do that, not what other programs send (including inside `[...] ...` criteria blocks).
pub fn starts_programs(run: &[Command]) -> bool {
    run.iter().any(|c| match c {
        Command::Exec(_) => true,
        Command::On(_, inner) => starts_programs(inner),
        _ => false,
    })
}

/// Hands a line of commands to the running window manager.
pub fn send(line: &str) -> Result<(), String> {
    if starts_programs(&parse_line(line)?) {
        return Err("exec is only for shortcuts in the config file".into());
    }
    let to = unsafe { FindWindowW(wide(crate::CLASS).as_ptr(), null()) };
    if to.is_null() {
        return Err("orbit-wm is not running".into());
    }
    let text = wide(line);
    let data = COPYDATASTRUCT { dwData: LINE, cbData: (text.len() * 2) as u32, lpData: text.as_ptr() as _ };
    let mut answer = 0;
    unsafe { SendMessageTimeoutW(to, WM_COPYDATA, 0, &data as *const _ as isize, SMTO_ABORTIFHUNG, 2000, &mut answer) };
    if answer == 1 { Ok(()) } else { Err(format!("orbit-wm did not do it: {line}")) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_path_in_quotes_stays_whole() {
        assert_eq!(super::split(r#""C:\a b\x.exe" -d ."#), (r"C:\a b\x.exe", "-d ."));
        assert_eq!(super::split("wt.exe  -d ."), ("wt.exe", "-d ."));
        assert_eq!(super::split("wt.exe"), ("wt.exe", ""));
    }

    #[test]
    fn ipc_rejects_nested_exec_inside_criteria() {
        assert!(super::parse_line(r#"[class="foo"] exec calc.exe"#).is_err());
        let nested = [orbit_wm::core::command::Command::On(
            orbit_wm::core::rules::Criteria::default(),
            vec![orbit_wm::core::command::Command::Exec("calc.exe".into())],
        )];
        assert!(super::starts_programs(&nested));
        let safe = super::parse_line(r#"[class="foo"] focus"#).unwrap();
        assert!(!super::starts_programs(&safe));
    }
}
