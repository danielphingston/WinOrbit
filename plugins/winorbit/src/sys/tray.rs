//! Notification-area icon: the visible way to open or quit WinOrbit in overlay mode.
use std::sync::OnceLock;

use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::menu::{item, popup};

pub const WM_TRAY: u32 = WM_APP + 11;
/// There is a new taskbar.
pub const WM_TASKBAR: u32 = WM_APP + 13;

/// The message with which Explorer tells everyone about its new taskbar.
pub fn taskbar_message() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

pub struct Tray(NOTIFYICONDATAW);

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            ..Default::default()
        };
        for (d, s) in d.szTip.iter_mut().zip("WinOrbit (Alt+`)".encode_utf16()) {
            *d = s;
        }
        unsafe {
            d.hIcon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        }
        let t = Tray(d);
        t.show();
        t
    }

    /// Again when Explorer has made a new taskbar: at sign-in it can come after us.
    pub fn show(&self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &self.0) };
    }

    /// Shows the context menu. Returns true when the user chose Quit.
    pub fn menu(&self) -> bool {
        popup(self.0.hWnd, vec![item("Quit WinOrbit", ())]).is_some()
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.0);
        }
    }
}
