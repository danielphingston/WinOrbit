//! Dialogs shown to the user.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

use super::take;

/// Lets the user choose a picture. Without Explorer the dialog can stall, so it must have a
/// thread of its own and no owner, which would tie that window's input to it.
pub fn pick_image() -> Option<String> {
    use windows::core::w;
    let kinds = [Common::COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.tif;*.tiff") }];
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetFileTypes(&kinds).ok()?;
        d.SetTitle(w!("Choose a wallpaper")).ok()?;
        crate::sys::hook::nudge();
        d.Show(HWND::default()).ok()?;
        Some(take(d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?))
    }
}
