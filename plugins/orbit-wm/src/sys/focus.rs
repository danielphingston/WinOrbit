//! Giving a window the foreground, which Windows guards.
use orbit_wm::core::tree::Win;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::windows::{class, h};

/// An unassigned key. WinOrbit and WinRust's bar take it as "the Win key was used", so that letting go of it opens nothing.
pub const VK_NOP: u16 = 0xE8;

/// Presses the no-op key. It also gives this program the right to change the foreground.
pub fn nudge() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_NOP, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let both = [key(0), key(KEYEVENTF_KEYUP)];
    unsafe { SendInput(2, both.as_ptr(), size_of::<INPUT>() as i32) };
}

pub fn front() -> Win {
    unsafe { GetForegroundWindow() as Win }
}

/// Whether only the desktop or the taskbar has the focus.
pub fn nobody() -> bool {
    let w = front();
    w == 0 || matches!(class(w).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
}

/// None: the desktop, for an empty workspace.
pub fn give(w: Option<Win>) {
    let to = w.unwrap_or(unsafe { GetShellWindow() } as Win);
    if to == 0 || front() == to {
        return;
    }
    // the answer alone is not enough: Windows can say yes and leave everything as it was
    let took = || unsafe { SetForegroundWindow(h(to)) != 0 } && front() == to;
    if !took() {
        nudge();
        if !took() {
            crate::log(&format!("Windows did not give the focus to {to:#x}"));
        }
    }
}
