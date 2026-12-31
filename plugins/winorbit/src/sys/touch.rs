//! What Windows knows about the touch screen.
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_DIGITIZER};

/// Whether this computer has a touch screen that works.
pub fn has_screen() -> bool {
    const READY: i32 = 0x80;
    const TOUCH: i32 = 0x01 | 0x02; // built in or external; the others are pens
    let is = unsafe { GetSystemMetrics(SM_DIGITIZER) };
    is & READY != 0 && is & TOUCH != 0
}
