//! What a taskbar would open: WinRust's panels while its bar runs, those of Windows otherwise.
use orbit_core::command::Panel;

use super::{hook, shell, snip, swap, winrust};

/// Blocking for a moment.
pub fn open(panel: Panel) -> Result<(), String> {
    match panel {
        // With Explorer the Snipping Tool works, and it knows more than the others.
        Panel::Snip if swap::explorer_running() => shell::open("ms-screenclip:", &[]),
        Panel::Record if swap::explorer_running() => keys(b'R', true),
        Panel::Snip if !winrust::running() => snip::launch(0, false),
        _ if winrust::running() => winrust::open(panel),
        Panel::QuickSettings => keys(b'A', false),
        Panel::Notifications => keys(b'N', false),
        Panel::BarSettings => shell::open("ms-settings:taskbar", &[]),
        Panel::Record => Err("Recording needs Explorer or WinRust's bar".into()),
        Panel::Snip => unreachable!("handled above"),
    }
}

fn keys(key: u8, shift: bool) -> Result<(), String> {
    if hook::win_plus(key, shift) { Ok(()) } else { Err("Windows did not take the shortcut".into()) }
}
