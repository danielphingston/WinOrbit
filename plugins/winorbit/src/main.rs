#![windows_subsystem = "windows"]
use std::process::ExitCode;

use std::time::Duration;

use winorbit::sys::{keys, shell, snip, stack, swap, taskbar};
use winorbit::{dev, host, store};

fn main() -> ExitCode {
    store::attach_console();
    store::log_panics();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    shell::init_com();
    let result = if has("--install-shell") {
        swap::install().map(|m| println!("{m}"))
    } else if has("--uninstall-shell") {
        swap::uninstall().map(|m| println!("{m}"))
    } else if let Some(i) = args.iter().position(|a| a == "--snip") {
        let ms = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(0);
        snip::run(Duration::from_millis(ms), has("--whole"))
    } else if let Some(i) = args.iter().position(|a| a == "--stack") {
        // Also into the log: this is how the map reports where it is stuck.
        let pid = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(0);
        stack::of(pid).map(|threads| {
            for t in threads {
                println!("{t}");
                store::log(&t);
            }
        })
    } else if has("--keys") {
        keys::listen(host::CLASS)
    } else if let Some(i) = args.iter().position(|a| a == "--install-keys") {
        keys::install(args.get(i + 1).map_or("", |s| s))
    } else if let Some(i) = args.iter().position(|a| a == "--guard-taskbar") {
        taskbar::guard(args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(0));
        Ok(())
    } else if has("--show-taskbar") {
        taskbar::guard(0);
        Ok(())
    } else if has("--remove-keys") {
        keys::remove()
    } else if let Some(i) = args.iter().position(|a| a == "--shots") {
        dev::shots(args.get(i + 1).map_or("shots", |s| s))
    } else {
        let start = match (has("--background"), has("--sign-in")) {
            (true, _) => host::Start::Hidden,
            (_, true) => host::Start::SignIn,
            _ => host::Start::Open,
        };
        host::run(has("--shell"), start)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            store::log(&format!("fatal: {e}"));
            eprintln!("winorbit: {e}");
            ExitCode::FAILURE
        }
    }
}
