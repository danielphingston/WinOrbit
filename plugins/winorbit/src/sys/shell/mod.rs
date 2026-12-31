//! Shell namespace: launching, icons, installed apps, recents, and the Winlogon shell swap.

mod apps;
mod dialogs;
mod folders;
mod images;
mod open;
mod registry;

use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::core::PWSTR;
use windows::Win32::System::Com::*;

pub use apps::{app_usage, installed_apps};
pub use dialogs::{pick_file, pick_folder, pick_image};
pub use folders::{app_data, home, pictures, program_files, recent_files, unix};
pub use images::{icon_to_pixels, load_image, read_image, save_png, shell_image, image_size};
pub use open::{handler_exe, open, powertoys, terminal};
pub use registry::{mark_startup_done, reg_set_dword, reg_string, set_user_shell, user_shell};

/// Call once on every thread that uses this module.
pub fn init_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
}

pub fn hidden(exe: &str) -> Command {
    let mut c = Command::new(exe);
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

unsafe fn take(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    s
}
