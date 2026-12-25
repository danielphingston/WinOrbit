//! The installed app list and how often each app was run.

use windows::core::{Result, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;

use super::take;
use crate::sys::wide;

// ---- installed apps -------------------------------------------------------------------

/// Every entry of the Start menu's app list as (display name, AppUserModelID).
pub fn installed_apps() -> Vec<(String, String)> {
    let go = || -> Result<Vec<(String, String)>> {
        let mut out = vec![];
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut one = [None];
                if items.Next(&mut one, None).is_err() {
                    break;
                }
                let [Some(item)] = one else { break };
                if let (Ok(name), Ok(id)) =
                    (item.GetDisplayName(SIGDN_NORMALDISPLAY), item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING))
                {
                    out.push((take(name), take(id)));
                }
            }
        }
        Ok(out)
    };
    go().unwrap_or_default()
}

/// (AppUserModelID, launches, last run as unix seconds) from Explorer's UserAssist counters.
pub fn app_usage() -> Vec<(String, u32, i64)> {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count";
    let mut out = vec![];
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(KEY).p(), 0, KEY_READ, &mut key).is_err() {
            return out;
        }
        for i in 0.. {
            let mut name = [0u16; 1024];
            let (mut nlen, mut data, mut dlen) = (name.len() as u32, [0u8; 256], 256u32);
            let r = RegEnumValueW(
                key,
                i,
                PWSTR(name.as_mut_ptr()),
                &mut nlen,
                None,
                None,
                Some(data.as_mut_ptr()),
                Some(&mut dlen),
            );
            if r == ERROR_NO_MORE_ITEMS || (r.is_err() && r != ERROR_MORE_DATA) {
                break;
            }
            if r.is_err() || dlen < 68 {
                continue;
            }
            let runs = u32::from_le_bytes(data[4..8].try_into().expect("4 bytes"));
            let ft = i64::from_le_bytes(data[60..68].try_into().expect("8 bytes"));
            let id = String::from_utf16_lossy(&name[..nlen as usize]).chars().map(rot13).collect();
            out.push((id, runs, if ft > 0 { ft / 10_000_000 - 11_644_473_600 } else { 0 }));
        }
        let _ = RegCloseKey(key);
    }
    out
}

fn rot13(c: char) -> char {
    match c {
        'a'..='m' | 'A'..='M' => (c as u8 + 13) as char,
        'n'..='z' | 'N'..='Z' => (c as u8 - 13) as char,
        _ => c,
    }
}
