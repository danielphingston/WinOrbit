//! orbit-wm: tiles the windows of the desktop as i3 does, next to WinOrbit.
#![windows_subsystem = "windows"]
mod app;
mod sys;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use orbit_wm::core::config::{Config, DEFAULT};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

/// The class of our hidden window. WinRust's bar and WinOrbit find us by it.
pub const CLASS: &str = "OrbitWm";

const HELP: &str = "orbit-wm: tiles windows as i3 does, next to WinOrbit

  orbit-wm                  starts it
  orbit-wm --check          lists the lines of the config file it does not understand
  orbit-wm --msg <command>  runs a command, as: orbit-wm --msg \"workspace 2\"
  orbit-wm --stop           ends it and puts all windows back
  orbit-wm --restore        brings back windows that were left hidden

The config file is %APPDATA%\\WinOrbit\\orbitwm.conf";

/// WinOrbit's folder, for the config file and the log.
pub fn folder() -> PathBuf {
    let dir = std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("WinOrbit");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn log(line: &str) {
    let path = folder().join("wm.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 500_000) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

/// The user's file, or the one we bring along, which is written there on the first start.
pub fn read_config() -> Config {
    let path = folder().join("orbitwm.conf");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            let _ = std::fs::write(&path, DEFAULT);
        } else {
            log(&format!("orbitwm.conf could not be read, the built-in one is used: {e}"));
        }
        DEFAULT.into()
    });
    Config::parse(&text)
}

fn running() -> bool {
    !unsafe { FindWindowW(sys::wide(CLASS).as_ptr(), std::ptr::null()) }.is_null()
}

/// WinRust's bar has a tiler of its own (Win+Alt+Y). Two of them would fight over every window.
fn other_tiler() -> bool {
    let file = folder().with_file_name("topbar-tiler.txt");
    std::fs::read_to_string(file).is_ok_and(|t| t.split_whitespace().next() == Some("1"))
}

fn start() -> Result<(), String> {
    if running() {
        return Err("orbit-wm is running already".into());
    }
    if other_tiler() {
        return Err("the tiler of WinRust's bar is on: turn it off with Win+Alt+Y first".into());
    }
    app::run()
}

fn check() -> Result<(), String> {
    let c = read_config();
    c.problems.iter().for_each(|(line, what)| println!("line {line}: {what}"));
    if c.problems.is_empty() {
        println!("{} shortcuts, no mistakes", c.binds.len());
        return Ok(());
    }
    Err(format!("{} lines are skipped", c.problems.len()))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let rest = args.get(1..).unwrap_or_default().join(" ");
    let done = match args.first().map(String::as_str) {
        None => start(),
        Some("--check") => check(),
        Some("--msg") => sys::shell::send(&rest),
        Some("--stop") => sys::shell::send("exit"),
        // it knows best where its windows belong
        Some("--restore") if running() => sys::shell::send("exit"),
        Some("--restore") => {
            sys::restore::from_file(&mut sys::cloak::Cloak::new());
            Ok(())
        }
        Some("--guard") => {
            sys::restore::guard(rest.parse().unwrap_or(0));
            Ok(())
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("unknown: {other}\n\n{HELP}")),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log(&e);
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
