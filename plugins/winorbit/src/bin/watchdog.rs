//! Runs WinOrbit as the shell and guarantees Explorer comes back.
//!
//!   orbital-watchdog                  used as the registered shell
//!   orbital-watchdog --trial <secs>   replaces Explorer for a while, then restores it
#![windows_subsystem = "windows"]
use std::process::{Child, Command};
use std::sync::mpsc::RecvTimeoutError;
use std::thread::sleep;
use std::time::{Duration, Instant};

use winorbit::store;
use winorbit::sys::swap;

const MAX_CRASHES: u32 = 3;

fn main() {
    store::attach_console();
    let args: Vec<String> = std::env::args().collect();
    let trial = args.iter().position(|a| a == "--trial").map(|i| {
        let secs = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(300);
        Instant::now() + Duration::from_secs(secs)
    });
    if trial.is_some() {
        swap::stop_explorer();
    }
    // On its own thread: the map should not have to wait for it.
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let host = std::thread::spawn(move || {
        store::log(&format!("watchdog: {}", swap::start_app_host()));
        while stopped.recv_timeout(Duration::from_secs(10)) == Err(RecvTimeoutError::Timeout) {
            swap::keep_app_host();
        }
    });
    supervise(trial);
    drop(stop);
    let _ = host.join();
    if !swap::start_explorer() {
        store::log("watchdog: Explorer did not come back up");
    }
}

/// How long after the start Explorer is closed again if it shows up. Until the app host has
/// taken over, any program that opens a folder makes Explorer the shell once more.
const CHANGEOVER: Duration = Duration::from_secs(20);

/// Returns when WinOrbit was quit, keeps crashing, or the trial is over, and also when Explorer
/// is back for good: two shells at once get in each other's way.
fn supervise(deadline: Option<Instant>) {
    let exe = std::env::current_exe().unwrap_or_default().with_file_name("winorbit.exe");
    let begun = Instant::now();
    let mut closed = 0;
    let mut crashes = 0;
    while crashes < MAX_CRASHES {
        let started = Instant::now();
        let mut child: Child = match Command::new(&exe).arg("--shell").spawn() {
            Ok(c) => c,
            Err(e) => return store::log(&format!("watchdog: cannot start {}: {e}", exe.display())),
        };
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => {}
                Err(e) => return store::log(&format!("watchdog: {e}")),
            }
            let mut back = swap::explorer_running();
            if back && closed < 2 && begun.elapsed() < CHANGEOVER {
                closed += 1;
                store::log("watchdog: Explorer came back during the changeover and is closed again");
                swap::stop_explorer();
                back = false;
            }
            if back {
                store::log("watchdog: Explorer is back, so WinOrbit made way");
            }
            if back || deadline.is_some_and(|d| Instant::now() >= d) {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
            sleep(Duration::from_millis(100));
        };
        if status.success() {
            return;
        }
        store::log(&format!("watchdog: winorbit ended with {status}"));
        crashes = if started.elapsed() > Duration::from_secs(60) { 1 } else { crashes + 1 };
    }
}
