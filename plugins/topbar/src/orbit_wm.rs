//! orbit-wm (`plugins/orbit-wm`), the tiling window manager. While it runs, the shortcuts it uses are its own, also Win+1..9,
//! and the windows it manages are not snapped or tiled by us. It says which in window properties, as those can be read by
//! every program, whatever its rights.

use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;

unsafe fn manager() -> Option<HWND> {
    let h = FindWindowW(wide("OrbitWm").as_ptr(), null());
    (!h.is_null()).then_some(h)
}

pub(crate) unsafe fn running() -> bool {
    manager().is_some()
}

/// The name of the property for a shortcut, as in orbit-wm's sys/hook.rs. `mods` are `sc::MOD_*`, which are the same there.
fn claim(mods: u32, vk: u32) -> String {
    format!("OrbitWm.{mods}.{vk}")
}

/// Is this key, with what is held, one of its shortcuts? Typing without Win, Ctrl or Alt is not looked up.
pub(crate) unsafe fn takes(vk: u32, mods: u32) -> bool {
    mods & !winrust_common::shortcuts::MOD_SHIFT != 0 && manager().is_some_and(|h| !GetPropW(h, wide(&claim(mods, vk)).as_ptr()).is_null())
}

/// Does it manage this window?
pub(crate) unsafe fn owns(w: HWND) -> bool {
    !GetPropW(w, wide("OrbitWmSpace").as_ptr()).is_null()
}

#[test]
fn win_and_a_number_is_named_as_orbit_wm_names_it() {
    use winrust_common::shortcuts as sc;
    assert_eq!((sc::MOD_ALT, sc::MOD_CONTROL, sc::MOD_SHIFT, sc::MOD_WIN), (1, 2, 4, 8));
    assert_eq!(claim(sc::MOD_WIN, 0x31), "OrbitWm.8.49");
}
