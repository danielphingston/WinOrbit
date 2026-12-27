//! orbit-wm (`plugins/orbit-wm`), the tiling window manager. While it runs, the shortcuts it uses are its own, also Win+1..9,
//! and the windows it manages are not snapped or tiled by us. It says which in window properties, as those can be read by
//! every program, whatever its rights.

use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;

const CLASS_W: &[u16] = &[b'O' as u16, b'r' as u16, b'b' as u16, b'i' as u16, b't' as u16, b'W' as u16, b'm' as u16, 0];
const SPACE_W: &[u16] = &[
    b'O' as u16, b'r' as u16, b'b' as u16, b'i' as u16, b't' as u16, b'W' as u16, b'm' as u16, b'S' as u16, b'p' as u16,
    b'a' as u16, b'c' as u16, b'e' as u16, 0,
];

unsafe fn manager() -> Option<HWND> {
    let h = FindWindowW(CLASS_W.as_ptr(), null());
    (!h.is_null()).then_some(h)
}

pub(crate) unsafe fn running() -> bool {
    manager().is_some()
}

/// Formats `OrbitWm.<mods>.<vk>\0` into a stack UTF-16 buffer (zero heap allocation inside WH_KEYBOARD_LL).
fn claim_wide(mods: u32, vk: u32) -> [u16; 32] {
    let mut buf = [0u16; 32];
    let mut n = 0usize;
    let push_bytes = |buf: &mut [u16; 32], n: &mut usize, s: &[u8]| {
        for &b in s {
            buf[*n] = b as u16;
            *n += 1;
        }
    };
    let push_u32 = |buf: &mut [u16; 32], n: &mut usize, mut v: u32| {
        let mut tmp = [0u8; 10];
        let mut k = 0;
        loop {
            tmp[k] = b'0' + (v % 10) as u8;
            k += 1;
            v /= 10;
            if v == 0 { break; }
        }
        while k > 0 {
            k -= 1;
            buf[*n] = tmp[k] as u16;
            *n += 1;
        }
    };
    push_bytes(&mut buf, &mut n, b"OrbitWm.");
    push_u32(&mut buf, &mut n, mods);
    push_bytes(&mut buf, &mut n, b".");
    push_u32(&mut buf, &mut n, vk);
    buf[n] = 0;
    buf
}

/// Is this key, with what is held, one of its shortcuts? Typing without Win, Ctrl or Alt is not looked up.
pub(crate) unsafe fn takes(vk: u32, mods: u32) -> bool {
    mods & !winrust_common::shortcuts::MOD_SHIFT != 0 && manager().is_some_and(|h| !GetPropW(h, claim_wide(mods, vk).as_ptr()).is_null())
}

/// Does it manage this window?
pub(crate) unsafe fn owns(w: HWND) -> bool {
    !GetPropW(w, SPACE_W.as_ptr()).is_null()
}

#[test]
fn win_and_a_number_is_named_as_orbit_wm_names_it() {
    use winrust_common::shortcuts as sc;
    assert_eq!((sc::MOD_ALT, sc::MOD_CONTROL, sc::MOD_SHIFT, sc::MOD_WIN), (1, 2, 4, 8));
    let w = claim_wide(sc::MOD_WIN, 0x31);
    let end = w.iter().position(|&c| c == 0).unwrap();
    assert_eq!(String::from_utf16(&w[..end]).unwrap(), "OrbitWm.8.49");
}
