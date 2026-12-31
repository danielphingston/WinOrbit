//! What a taskbar would open: WinRust's panels while its bar runs, those of Windows otherwise.
use orbit_core::command::Panel;

use super::{hook, shell, snip, swap, taskbar, winrust};

/// Blocking for a moment. `tray` is where the button for the tray icons is, in screen pixels.
pub fn open(panel: Panel, tray: Option<(i32, i32)>) -> Result<(), String> {
    match panel {
        // With Explorer the Snipping Tool works, and it knows more than the others.
        Panel::Snip if swap::explorer_running() => shell::open("ms-screenclip:", &[]),
        Panel::Record if swap::explorer_running() => keys(b'R', true),
        Panel::Snip if !winrust::running() => snip::launch(0, false),
        Panel::Sound => shell::open("ms-settings:sound", &[]),
        _ if winrust::running() => winrust::open(panel, tray),
        Panel::QuickSettings => keys(b'A', false),
        Panel::Notifications => keys(b'N', false),
        Panel::Tray if swap::explorer_running() => {
            taskbar::peek();
            std::thread::sleep(std::time::Duration::from_millis(80));
            keys(b'B', false)?;
            std::thread::sleep(std::time::Duration::from_millis(90));
            let _ = hook::tap_space();
            Ok(())
        }
        Panel::Tray => Err("Tray icons require Explorer or WinRust's bar".into()),
        Panel::BarSettings => shell::open("ms-settings:taskbar", &[]),
        Panel::Record => Err("Recording needs Explorer or WinRust's bar".into()),
        Panel::Snip => unreachable!("handled above"),
    }
}

fn keys(key: u8, shift: bool) -> Result<(), String> {
    if hook::win_plus(key, shift) { Ok(()) } else { Err("Windows did not take the shortcut".into()) }
}
