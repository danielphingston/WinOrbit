//! Puts files on the clipboard, as Explorer does, so that they can be pasted into a folder, a mail or a chat.
use std::sync::Arc;

use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Shell::DROPFILES;

const CF_HDROP: u32 = 15;
/// What the one who pastes them should do: copy, not move.
const COPY: u32 = 1;

/// The names as Windows wants them: after a header, each ended by a zero, and one more at the end.
fn names(paths: &[Arc<str>]) -> Vec<u16> {
    let mut out: Vec<u16> = paths.iter().flat_map(|p| p.encode_utf16().chain([0])).collect();
    out.push(0);
    out
}

/// Memory that the clipboard can take over.
unsafe fn shared(bytes: &[u8]) -> Result<HGLOBAL> {
    let m = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
    let p = GlobalLock(m) as *mut u8;
    if p.is_null() {
        return Err(windows::core::Error::from_win32());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    let _ = GlobalUnlock(m);
    Ok(m)
}

pub fn copy_files(owner: HWND, paths: &[Arc<str>]) -> Result<()> {
    let head = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: TRUE, ..Default::default() };
    unsafe {
        let mut bytes = std::slice::from_raw_parts(&head as *const _ as *const u8, size_of::<DROPFILES>()).to_vec();
        bytes.extend(names(paths).into_iter().flat_map(u16::to_le_bytes));
        let (files, how) = (shared(&bytes)?, shared(&COPY.to_le_bytes())?);
        OpenClipboard(owner)?;
        let done = EmptyClipboard()
            .and_then(|_| SetClipboardData(CF_HDROP, HANDLE(files.0)))
            .and_then(|_| SetClipboardData(RegisterClipboardFormatW(w!("Preferred DropEffect")), HANDLE(how.0)));
        let _ = CloseClipboard();
        done.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_list_of_names_ends_with_two_zeros() {
        assert_eq!(super::names(&["a".into(), "bc".into()]), [97, 0, 98, 99, 0, 0]);
    }
}
