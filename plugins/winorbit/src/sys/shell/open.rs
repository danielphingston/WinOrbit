//! Opening things: programs, documents, Store apps, terminals.

use std::path::Path;
use std::process::Command;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Storage::FileSystem::SearchPathW;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::sys::{from_wide, wide};

// ---- launching ------------------------------------------------------------------------

/// Opens anything the shell can: exe, document, folder, URL, `shell:AppsFolder\<id>`.
pub fn open(target: &str, args: &[String]) -> std::result::Result<(), String> {
    if let Some(id) = target.strip_prefix(r"shell:AppsFolder\").filter(|id| id.contains('!')) {
        return activate(id);
    }
    let quoted: Vec<String> = args.iter().map(|a| quote_arg(a)).collect();
    let (file, params) = (wide(target), wide(&quoted.join(" ")));
    let dir = Path::new(target).parent().filter(|d| d.is_dir()).map(|d| wide(&d.to_string_lossy()));
    let r = unsafe {
        ShellExecuteW(
            None,
            None,
            file.p(),
            if args.is_empty() { PCWSTR::null() } else { params.p() },
            dir.as_ref().map_or(PCWSTR::null(), |d| d.p()),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute returns a fake HINSTANCE; values up to 32 are errors.
    if r.0 as usize > 32 {
        Ok(())
    } else {
        Err(format!("Could not open {target}"))
    }
}

/// Starts a packaged (Store) app by its id. Unlike opening its shell address, this also works
/// while Explorer is not the shell, and it reports failures.
fn activate(id: &str) -> std::result::Result<(), String> {
    unsafe {
        CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
            .and_then(|m| {
                // Lets the app's own process come to the front in our place.
                let _ = CoAllowSetForegroundWindow(&m, None);
                m.ActivateApplication(wide(id).p(), PCWSTR::null(), AO_NONE)
            })
            .map(|_| ())
            .map_err(|e| format!("Could not start the app: {}", e.message()))
    }
}

pub fn terminal(dir: &str) -> std::result::Result<(), String> {
    open("wt.exe", &["-d".into(), dir.into()]).or_else(|_| {
        Command::new("powershell.exe").current_dir(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    })
}

pub fn powertoys() -> std::result::Result<(), String> {
    if crate::sys::hook::send_powertoys_hotkey() {
        Ok(())
    } else {
        Err("Could not send Win+Alt+Space".into())
    }
}

/// The program behind a URL scheme or a bare executable name.
pub fn handler_exe(command: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    unsafe {
        if let Some((scheme, _)) = command.split_once("://") {
            let mut n = buf.len() as u32;
            let out = PWSTR(buf.as_mut_ptr());
            AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, wide(scheme).p(), None, out, &mut n).ok().ok()?;
        } else if SearchPathW(None, wide(command).p(), windows::core::w!(".exe"), Some(&mut buf), None) == 0 {
            return None;
        }
    }
    Some(from_wide(&buf))
}

/// Quotes one argument using Windows `CommandLineToArgvW` rules (handles spaces, quotes, and trailing backslashes).
fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut slashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => slashes += 1,
            '"' => {
                for _ in 0..slashes * 2 + 1 { out.push('\\'); }
                out.push('"');
                slashes = 0;
            }
            c => {
                for _ in 0..slashes { out.push('\\'); }
                out.push(c);
                slashes = 0;
            }
        }
    }
    for _ in 0..slashes * 2 { out.push('\\'); }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::quote_arg;

    #[test]
    fn quotes_windows_arguments_with_spaces_quotes_and_trailing_backslashes() {
        assert_eq!(quote_arg("-d"), "-d");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg(r"C:\My Folder\"), r#""C:\My Folder\\""#);
        assert_eq!(quote_arg(r#"a "b" c"#), r#""a \"b\" c""#);
        assert_eq!(quote_arg(r#"a \"b"#), r#""a \\\"b""#);
    }
}
