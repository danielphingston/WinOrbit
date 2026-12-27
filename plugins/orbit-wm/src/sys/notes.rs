//! What we note on the windows of others, for WinOrbit's map and WinRust's bar.
use orbit_wm::core::geom::Rect;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::System::DataExchange::GlobalAddAtomW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;
use super::windows::h;

/// On every window we manage: the number of its workspace. WinOrbit and WinRust's bar look for it.
pub const SPACE_PROP: &str = "OrbitWmSpace";

/// Notes the workspace on the window; None takes the note off.
pub fn mark(w: Win, space: Option<&str>) {
    let name = wide(SPACE_PROP);
    unsafe {
        match space {
            Some(s) => _ = SetPropW(h(w), name.as_ptr(), space_value(s) as _),
            None => {
                RemovePropW(h(w), name.as_ptr());
                label(w, None);
            }
        }
    }
}

/// Notes on a tab where its title is, and whether it is the one in front. WinOrbit's map reads this, too.
pub fn label(w: Win, title: Option<(Rect, bool)>) {
    let name = wide("OrbitWmTab");
    unsafe {
        match title {
            Some((r, on)) => _ = SetPropW(h(w), name.as_ptr(), packed(&r, on) as usize as _),
            None => _ = RemovePropW(h(w), name.as_ptr()),
        }
    }
}

/// From the lowest bits: x, y and width with 16 bits each, height with 15, and one for `on`.
fn packed(r: &Rect, on: bool) -> u64 {
    let part = |v: i32| v as u16 as u64;
    part(r.x) | part(r.y) << 16 | part(r.w.max(1)) << 32 | (part(r.h) & 0x7FFF) << 48 | (on as u64) << 63
}

/// WinOrbit's map reads this: the number of the workspace, or an atom (0xC000 and up) with its name.
fn space_value(space: &str) -> usize {
    let number = space.parse().ok().filter(|n| (1..1000).contains(n));
    // no atom is left, or the name is too long for one: any value that is not 0 still says that the window is ours
    number.unwrap_or_else(|| (unsafe { GlobalAddAtomW(wide(space).as_ptr()) } as usize).max(1000))
}

pub fn marked(w: Win) -> bool {
    unsafe { !GetPropW(h(w), wide(SPACE_PROP).as_ptr()).is_null() }
}
