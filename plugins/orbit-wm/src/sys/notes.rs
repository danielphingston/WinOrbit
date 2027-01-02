//! What we note on the windows of others, for WinOrbit's map and WinRust's bar.
use std::collections::HashMap;
use std::ptr::null;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, OnceLock};

use orbit_wm::core::geom::Rect;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::System::DataExchange::{GlobalAddAtomW, GlobalDeleteAtom};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;
use super::windows::h;

/// On every window we manage: the number of its workspace. WinOrbit and WinRust's bar look for it.
pub const SPACE_PROP: &str = "OrbitWmSpace";

/// Workspace names we registered in the session Global Atom Table (capped so IPC/configs cannot exhaust it).
const MAX_ATOMS: usize = 64;
static ATOMS: LazyLock<Mutex<HashMap<String, u16>>> = LazyLock::new(Default::default);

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
    if let Some(number) = space.parse().ok().filter(|n| (1..1000).contains(n)) {
        return number;
    }
    let mut map = ATOMS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&atom) = map.get(space) {
        return (atom as usize).max(1000);
    }
    if map.len() >= MAX_ATOMS {
        return 1000;
    }
    let atom = unsafe { GlobalAddAtomW(wide(space).as_ptr()) };
    if atom >= 0xC000 {
        map.insert(space.to_string(), atom);
        atom as usize
    } else {
        1000
    }
}

/// Releases every global atom we registered, so none stay behind in the session table after exit.
pub fn cleanup() {
    let mut map = ATOMS.lock().unwrap_or_else(|e| e.into_inner());
    for (_, atom) in map.drain() {
        unsafe { GlobalDeleteAtom(atom) };
    }
}

pub fn marked(w: Win) -> bool {
    unsafe { !GetPropW(h(w), wide(SPACE_PROP).as_ptr()).is_null() }
}

/// Publishes an out-of-reach (admin) Workspace 1 window on orbit-wm's own window so WinOrbit keeps listing it while cloaked.
pub fn mark_admin(host: Win, w: Win, on: bool) {
    let prop = wide(&format!("OrbitWmAdmin.{}", w as usize));
    unsafe {
        if on { _ = SetPropW(h(host), prop.as_ptr(), 1usize as _); } else { _ = RemovePropW(h(host), prop.as_ptr()); }
    }
}

/// Publishes on orbit-wm's own window whether Workspace 1 is currently active (`1` = yes, `2` = no, removed = paused/off).
pub fn set_on_desktop(w: Win, on: Option<bool>) {
    static LAST: AtomicU8 = AtomicU8::new(0);
    static MSG: OnceLock<u32> = OnceLock::new();
    let name = wide("OrbitWmOn1");
    let next = match on {
        Some(true) => 1u8,
        Some(false) => 2u8,
        None => 0u8,
    };
    unsafe {
        match on {
            Some(true) => _ = SetPropW(h(w), name.as_ptr(), 1usize as _),
            Some(false) => _ = SetPropW(h(w), name.as_ptr(), 2usize as _),
            None => _ = RemovePropW(h(w), name.as_ptr()),
        }
        if LAST.swap(next, Relaxed) != next {
            let msg = *MSG.get_or_init(|| RegisterWindowMessageW(wide("OrbitWmOn1Changed").as_ptr()));
            let map = FindWindowW(wide("WinOrbitMap").as_ptr(), null());
            if msg != 0 && !map.is_null() {
                let _ = PostMessageW(map, msg, next as usize, 0);
            }
        }
    }
}
