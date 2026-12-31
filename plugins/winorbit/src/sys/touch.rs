//! What Windows knows about the touch screen, and its keyboard.
use windows::core::factory;
use windows::Win32::Foundation::{BOOL, HWND, WPARAM};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::IInputPaneInterop;
use windows::Win32::UI::Controls::{
    SetWindowFeedbackSetting, FEEDBACK_TOUCH_PRESSANDHOLD, POINTER_DEVICE_INFO, POINTER_DEVICE_TYPE_TOUCH,
};
use windows::Win32::UI::Input::Pointer::{GetPointerDevices, GetPointerType};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::ViewManagement::InputPane;

/// Answer to WM_POINTERACTIVATE that leaves the window in front alone.
pub const PA_NOACTIVATE: isize = 3;

/// Whether this computer has a touch screen that works.
pub fn has_screen() -> bool {
    const READY: i32 = 0x80;
    const TOUCH: i32 = 0x01 | 0x02; // built in or external; the others are pens
    let is = unsafe { GetSystemMetrics(SM_DIGITIZER) };
    is & READY != 0 && is & TOUCH != 0
}

/// A tablet without its keyboard, as far as Windows can tell.
pub fn is_tablet() -> bool {
    has_screen() && unsafe { GetSystemMetrics(SM_CONVERTIBLESLATEMODE) } == 0
}

/// The screen that can be touched.
pub fn monitor() -> Option<HMONITOR> {
    let mut n = 0;
    unsafe {
        GetPointerDevices(&mut n, None).ok()?;
        let mut all = vec![POINTER_DEVICE_INFO::default(); n as usize];
        GetPointerDevices(&mut n, Some(all.as_mut_ptr())).ok()?;
        all.iter().take(n as usize).find(|d| d.pointerDeviceType == POINTER_DEVICE_TYPE_TOUCH && !d.monitor.is_invalid()).map(|d| d.monitor)
    }
}

/// The number of the pointer a WM_POINTER message is about.
pub fn id(w: WPARAM) -> u32 {
    w.0 as u32 & 0xFFFF
}

/// Whether Windows took the finger away rather than the user, as for a palm.
pub fn cancelled(w: WPARAM) -> bool {
    w.0 >> 16 & 0x8000 != 0
}

/// A finger, not a pen. Windows goes on turning pens into a mouse, which suits them.
pub fn is_finger(w: WPARAM) -> bool {
    let mut kind = POINTER_INPUT_TYPE::default();
    unsafe { GetPointerType(id(w), &mut kind) }.is_ok() && kind == PT_TOUCH
}

/// Holding a finger down is ours to show, so Windows need not draw its square for a right-click.
pub fn quiet(hwnd: HWND) {
    let off = BOOL(0);
    unsafe {
        let _ = SetWindowFeedbackSetting(hwnd, FEEDBACK_TOUCH_PRESSANDHOLD, 0, size_of::<BOOL>() as u32, Some(&off as *const _ as _));
    }
}

/// Brings up the keyboard on the screen, or puts it away. It types into this window.
pub fn keyboard(hwnd: HWND, on: bool) -> windows::core::Result<bool> {
    let pane: InputPane = unsafe { factory::<InputPane, IInputPaneInterop>()?.GetForWindow(hwnd)? };
    if on { pane.TryShow() } else { pane.TryHide() }
}
