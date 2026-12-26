//! Native popup menus described as data.
use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::wide;

pub enum Entry<T> {
    /// Label, whether it is ticked, and what it stands for.
    Item(String, bool, T),
    Sub(String, Vec<Entry<T>>),
    /// A slider for the volume: 0 to 100, and whether it is muted. Only the map's own menus have it.
    Level(u8, bool),
    Line,
}

pub fn item<T>(label: impl Into<String>, value: T) -> Entry<T> {
    Entry::Item(label.into(), false, value)
}

unsafe fn build<T>(entries: Vec<Entry<T>>, values: &mut Vec<T>) -> windows::core::Result<HMENU> {
    let m = CreatePopupMenu()?;
    for e in entries {
        // Failing to add one entry leaves a shorter menu, which is still usable.
        let _ = match e {
            Entry::Item(label, on, value) => {
                values.push(value);
                let flags = MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
                // "&" would underline the next letter instead of showing.
                AppendMenuW(m, flags, values.len(), wide(&label.replace('&', "&&")).p())
            }
            Entry::Sub(label, inner) => {
                let sub = build(inner, values)?;
                AppendMenuW(m, MF_POPUP, sub.0 as usize, wide(&label.replace('&', "&&")).p())
            }
            Entry::Level(..) => Ok(()),
            Entry::Line => AppendMenuW(m, MF_SEPARATOR, 0, w!("")),
        };
    }
    Ok(m)
}

/// Shows a menu at the cursor and waits for a choice.
pub fn popup<T>(owner: HWND, entries: Vec<Entry<T>>) -> Option<T> {
    let mut values = vec![];
    unsafe {
        let m = build(entries, &mut values).ok()?;
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Required for the menu to close when the user clicks elsewhere.
        let _ = SetForegroundWindow(owner);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, owner, None);
        let _ = DestroyMenu(m);
        (r.0 > 0).then(|| values.swap_remove(r.0 as usize - 1))
    }
}
