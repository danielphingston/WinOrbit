//! The user's registry values, sign-in markers and the Winlogon shell override.

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;

use crate::sys::{from_wide, wide};

// ---- registry -------------------------------------------------------------------------

pub fn reg_string(sub: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(sub).p(),
            wide(name).p(),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut n),
        )
        .ok()
        .ok()?;
    }
    Some(from_wide(&buf))
}

fn reg_set(sub: &str, name: &str, ty: REG_VALUE_TYPE, data: &[u8]) -> std::result::Result<(), String> {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(sub).p(),
            wide(name).p(),
            ty.0,
            Some(data.as_ptr() as _),
            data.len() as u32,
        )
        .ok()
        .map_err(|e| format!("Registry write failed: {}", e.message()))
    }
}

pub fn reg_set_dword(sub: &str, name: &str, v: u32) -> std::result::Result<(), String> {
    reg_set(sub, name, REG_DWORD, &v.to_le_bytes())
}

/// Tells Explorer that this session's sign-in programs have already been started. The keys are
/// volatile, so they are gone after signing out.
pub fn mark_startup_done() {
    let mut session = 0;
    unsafe {
        let _ = ProcessIdToSessionId(std::process::id(), &mut session);
        for name in ["RunStuffHasBeenRun", "StartupHasBeenRun"] {
            let sub = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\{name}");
            let mut key = HKEY::default();
            let made = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(&sub).p(),
                0,
                None,
                REG_OPTION_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            );
            if made.is_ok() {
                let _ = RegCloseKey(key);
            }
        }
    }
}

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";

/// The per-user shell override. None means Windows starts Explorer.
pub fn user_shell() -> Option<String> {
    reg_string(WINLOGON, "Shell").filter(|s| !s.is_empty())
}

pub fn set_user_shell(value: Option<&str>) -> std::result::Result<(), String> {
    match value {
        Some(v) => {
            let bytes: Vec<u8> = v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            reg_set(WINLOGON, "Shell", REG_SZ, &bytes)
        }
        None => {
            let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(WINLOGON).p(), wide("Shell").p()) };
            if r.is_ok() || r == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err("Could not clear the Shell value".into())
            }
        }
    }
}
