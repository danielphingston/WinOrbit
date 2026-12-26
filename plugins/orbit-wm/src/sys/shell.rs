//! Starting programs, and the line of text other programs can send us.
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;

/// Marks our text among other WM_COPYDATA messages.
pub const LINE: usize = 0x4F57_4D31;

/// The program and its arguments.
fn split(line: &str) -> (&str, &str) {
    let line = line.trim();
    match line.strip_prefix('"').and_then(|l| l.split_once('"')) {
        Some((file, args)) => (file, args.trim()),
        None => line.split_once(char::is_whitespace).map_or((line, ""), |(f, a)| (f, a.trim())),
    }
}

/// Starts a program, or opens a file, folder or address. On a thread of its own, as Windows can take its time.
pub fn start(line: &str) {
    let line = line.to_string();
    std::thread::spawn(move || {
        let (file, args) = split(&line);
        let (f, a) = (wide(file), wide(args));
        let r = unsafe { ShellExecuteW(null_mut(), null(), f.as_ptr(), a.as_ptr(), null(), SW_SHOWNORMAL) };
        if r as isize <= 32 {
            crate::log(&format!("could not start {line} ({})", r as isize));
        }
    });
}

/// Hands a line of commands to the running window manager.
pub fn send(line: &str) -> Result<(), String> {
    let to = unsafe { FindWindowW(wide(crate::CLASS).as_ptr(), null()) };
    if to.is_null() {
        return Err("orbit-wm is not running".into());
    }
    let text = wide(line);
    let data = COPYDATASTRUCT { dwData: LINE, cbData: (text.len() * 2) as u32, lpData: text.as_ptr() as _ };
    let mut answer = 0;
    unsafe { SendMessageTimeoutW(to, WM_COPYDATA, 0, &data as *const _ as isize, SMTO_ABORTIFHUNG, 2000, &mut answer) };
    if answer == 1 { Ok(()) } else { Err(format!("not understood: {line}")) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_path_in_quotes_stays_whole() {
        assert_eq!(super::split(r#""C:\a b\x.exe" -d ."#), (r"C:\a b\x.exe", "-d ."));
        assert_eq!(super::split("wt.exe  -d ."), ("wt.exe", "-d ."));
        assert_eq!(super::split("wt.exe"), ("wt.exe", ""));
    }
}
