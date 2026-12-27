//! A menu of Windows' own at the pointer.
use std::ptr::{null, null_mut};
use std::sync::Once;

use orbit_wm::core::menu::{Choice, Entry};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{focus, wide};

/// To our own window: open the menu.
pub const WM_MENU: u32 = WM_APP + 4;

/// Dark menus where Windows is dark. They stay light unless a program asks, by a function without a name (uxtheme's 135).
fn dark() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let lib = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if lib.is_null() {
            return;
        }
        if let Some(f) = GetProcAddress(lib, 135 as *const u8) {
            // 1 is "as Windows is". In its first version it took yes or no, for which 1 does the same
            std::mem::transmute::<unsafe extern "system" fn() -> isize, extern "system" fn(i32) -> i32>(f)(1);
        }
    });
}

fn build(entries: &[Entry], choices: &mut Vec<Choice>) -> HMENU {
    unsafe {
        let m = CreatePopupMenu();
        for e in entries {
            // "&" would underline the next letter instead of showing
            let text = |t: &str| wide(&t.replace('&', "&&"));
            match e {
                Entry::Item(t, on, choice) => {
                    choices.push(choice.clone());
                    AppendMenuW(m, if *on { MF_CHECKED } else { MF_STRING }, choices.len(), text(t).as_ptr());
                }
                Entry::Sub(t, inner) => _ = AppendMenuW(m, MF_POPUP, build(inner, choices) as usize, text(t).as_ptr()),
                Entry::Title(t) => _ = AppendMenuW(m, MF_GRAYED, 0, text(t).as_ptr()),
                Entry::Line => _ = AppendMenuW(m, MF_SEPARATOR, 0, null()),
            }
        }
        m
    }
}

/// Shows it and waits for a choice. Our other messages are handled meanwhile.
pub fn show(owner: HWND, entries: &[Entry]) -> Option<Choice> {
    dark();
    let mut choices = vec![];
    let menu = build(entries, &mut choices);
    let got = unsafe {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        // without the focus it would not close on a click elsewhere
        if SetForegroundWindow(owner) == 0 || GetForegroundWindow() != owner {
            focus::nudge();
            SetForegroundWindow(owner);
        }
        let got = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, owner, null());
        DestroyMenu(menu);
        PostMessageW(owner, WM_NULL, 0, 0); // or the next one could close at once
        got
    };
    (got > 0).then(|| choices.swap_remove(got as usize - 1))
}
