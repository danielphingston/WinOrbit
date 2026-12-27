//! Everything that talks to Windows.
pub mod cloak;
pub mod dock;
pub mod events;
pub mod flight;
pub mod picture;
pub mod popup;
pub mod focus;
pub mod frames;
pub mod hook;
pub mod icons;
mod wheel;
pub mod notes;
pub mod restore;
pub mod screens;
pub mod shell;
pub mod strips;
pub mod windows;

/// UTF-16 with the NUL that Windows expects.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn from_wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
}

#[cfg(test)]
mod live_tests;
