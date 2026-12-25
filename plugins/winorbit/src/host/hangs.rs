//! Notices when the main loop is stuck.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

use crate::store;

/// The message being handled, 1 while drawing and 0 while waiting, for the log.
pub(super) static BUSY: AtomicU32 = AtomicU32::new(0);
/// Turns of the main loop so far.
pub(super) static TURNS: AtomicU32 = AtomicU32::new(0);

/// Runs a modal loop, such as a menu, in which the main loop waits for the user.
pub(super) fn waiting<T>(modal: impl FnOnce() -> T) -> T {
    let busy = BUSY.swap(0, Relaxed);
    let out = modal();
    BUSY.store(busy, Relaxed);
    out
}

/// Notes in the log where the map is stuck. As the shell it then ends itself, so that the
/// watchdog starts a fresh one.
pub(super) fn watch_for_hangs(shell: bool) {
    let every = std::time::Duration::from_millis(500);
    std::thread::spawn(move || {
        let mut stall = Stall::default();
        loop {
            std::thread::sleep(every);
            let busy = BUSY.load(Relaxed);
            match stall.sample(busy, TURNS.load(Relaxed)) {
                // Three seconds within a single turn of the main loop.
                6 => {
                    store::log(&format!("the map is stuck handling message {busy:#x}"));
                    if let Ok(exe) = std::env::current_exe() {
                        let me = std::process::id().to_string();
                        let _ = std::process::Command::new(exe).args(["--stack", &me]).status();
                    }
                }
                14.. if shell => unsafe {
                    store::log("the map stayed stuck and is started again");
                    let _ = TerminateProcess(GetCurrentProcess(), 2);
                },
                _ => {}
            }
        }
    });
}

/// Counts for how many looks in a row the main loop has been busy with the same turn. Being
/// busy at every look is normal: that is what a long animation looks like.
#[derive(Default)]
struct Stall {
    turn: u32,
    looks: u32,
}

impl Stall {
    fn sample(&mut self, busy: u32, turn: u32) -> u32 {
        self.looks = if busy != 0 && turn == self.turn { self.looks + 1 } else { 0 };
        self.turn = turn;
        self.looks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_animation_is_not_a_freeze() {
        let mut s = Stall::default();
        assert!((1..100).all(|turn| s.sample(1, turn) == 0));
        // Waiting for input takes as long as it takes.
        assert!((0..100).all(|_| s.sample(0, 99) == 0));
        assert_eq!((0..6).map(|_| s.sample(1, 99)).last(), Some(6));
        assert_eq!(s.sample(1, 100), 0);
    }
}
