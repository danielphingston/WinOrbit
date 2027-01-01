//! Everything that talks to Windows.
pub mod audio;
pub mod bars;
pub mod clipboard;
pub mod ear;
pub mod gfx;
pub mod handle;
pub mod hook;
mod win_used;
pub mod keys;
pub mod link;
pub mod menu;
pub mod pad;
pub mod priority;
pub mod panels;
pub mod pdf;
pub mod player;
pub mod settings;
pub mod shell;
pub mod shellkeys;
pub mod snip;
pub mod stack;
pub mod swap;
pub mod taskbar;
pub mod tiling;
pub mod touch;
pub mod tray;
pub mod tray_host;
pub mod video;
pub mod windows;
pub mod winrust;

use ::windows::core::PCWSTR;

/// NUL-terminated UTF-16 string that lives as long as the value.
pub struct Wide(Vec<u16>);

impl Wide {
    pub fn p(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

pub fn wide(s: &str) -> Wide {
    Wide(s.encode_utf16().chain([0]).collect())
}

pub fn from_wide(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}
