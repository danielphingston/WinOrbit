//! Dialogs shown to the user.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

use super::take;

/// Lets the user choose a picture. Without Explorer the dialog can stall, so it must have a
/// thread of its own and no owner, which would tie that window's input to it.
pub fn pick_image() -> Option<String> {
    let kinds = [Common::COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.tif;*.tiff") }];
    open_dialog(w!("Choose a wallpaper"), &kinds, FILEOPENDIALOGOPTIONS(0))
}

/// Lets the user pick a folder to pin.
pub fn pick_folder() -> Option<String> {
    open_dialog(w!("Choose a folder to pin"), &[], FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
}

/// Lets the user pick any file or program to pin.
pub fn pick_file() -> Option<String> {
    let kinds = [
        Common::COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
        Common::COMDLG_FILTERSPEC { pszName: w!("Programs & shortcuts"), pszSpec: w!("*.exe;*.lnk;*.bat;*.cmd;*.msc") },
    ];
    open_dialog(w!("Choose a file or app to pin"), &kinds, FOS_FORCEFILESYSTEM)
}

fn open_dialog(title: PCWSTR, kinds: &[Common::COMDLG_FILTERSPEC], opts: FILEOPENDIALOGOPTIONS) -> Option<String> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if !kinds.is_empty() {
            d.SetFileTypes(kinds).ok()?;
        }
        if opts.0 != 0 {
            let cur = d.GetOptions().unwrap_or_default();
            d.SetOptions(cur | opts).ok()?;
        }
        d.SetTitle(title).ok()?;
        crate::sys::hook::nudge();
        d.Show(HWND::default()).ok()?;
        Some(take(d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?))
    }
}
