//! Gives every window back, whatever happens to us. The places from before are in a file, and a second copy of this
//! program waits for the first to end. A cloaked window can be reached in no other way.
use std::collections::HashMap;
use std::mem::zeroed;
use std::path::PathBuf;
use std::process::{Child, Command};

use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, RECT};
use windows_sys::Win32::System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::cloak::Cloak;
use super::windows::{corners, exists, h, mark, marked, minimised, pid, restyle, shown, style};

/// Process, show state, normal place and style of a window before we first moved it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Before {
    pub pid: u32,
    show: u32,
    normal: [i32; 4],
    pub style: u32,
}

pub type Kept = HashMap<Win, Before>;

/// As `show`: we never moved it, so there is nothing to put back.
const AS_IT_IS: u32 = 99;
/// As `show`: out-of-reach (admin) window that cannot carry `OrbitWmSpace`, so crash recovery still uncloaks it.
const ADMIN: u32 = 98;

pub fn look(w: Win) -> Option<Before> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..unsafe { zeroed() } };
    let r = (unsafe { GetWindowPlacement(h(w), &mut p) } != 0).then_some(p.rcNormalPosition)?;
    Some(Before { pid: pid(w), show: p.showCmd, normal: [r.left, r.top, r.right, r.bottom], style: style(w) })
}

/// For a window that is only shown and hidden.
pub fn untouched(w: Win) -> Before {
    Before { pid: pid(w), show: AS_IT_IS, normal: [0; 4], style: 0 }
}

/// For an out-of-reach (admin) window that is only cloaked and uncloaked on Desktop Workspace 1.
pub fn untouched_admin(w: Win) -> Before {
    Before { pid: pid(w), show: ADMIN, normal: [0; 4], style: 0 }
}

impl Before {
    /// True for windows we only cloak/uncloak (fullscreen games and admin windows) so resume never overwrites their marker.
    pub fn is_untouched(&self) -> bool {
        self.show == AS_IT_IS || self.show == ADMIN
    }
}

fn file() -> PathBuf {
    crate::folder().join("wm-windows.txt")
}

/// Nothing may be hidden unless this has worked. Atomic replace so a crash mid-write never leaves an empty restore file.
pub fn write(kept: &Kept) -> bool {
    let dst = file();
    let tmp = dst.with_extension("txt.tmp");
    let line = |(w, b): (&Win, &Before)| format!("{w} {} {} {} {} {} {} {}\n", b.pid, b.show, b.normal[0], b.normal[1], b.normal[2], b.normal[3], b.style);
    let data: String = kept.iter().map(line).collect();
    std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, &dst)).is_ok()
}

fn read() -> Kept {
    let text = std::fs::read_to_string(file()).unwrap_or_default();
    text.lines().filter_map(parse).collect()
}

fn parse(line: &str) -> Option<(Win, Before)> {
    let v: Vec<i64> = line.split_whitespace().map(|n| n.parse().ok()).collect::<Option<_>>()?;
    let &[w, pid, show, l, t, r, b, style] = v.as_slice() else { return None };
    Some((w as Win, Before { pid: pid as u32, show: show as u32, normal: [l as i32, t as i32, r as i32, b as i32], style: style as u32 }))
}

/// Shows them all, where they were.
pub fn give_back(kept: &Kept, cloak: &mut Cloak) {
    // others were closed, and their number may belong to another window by now
    let there = || kept.iter().filter(|(w, b)| exists(**w) && pid(**w) == b.pid);
    cloak.show_now(there().filter(|(w, b)| b.show == ADMIN || marked(**w)).map(|(&w, _)| w).collect());
    for (&w, b) in there() {
        // without our mark it was minimised by the user, or is on another virtual desktop, and stays that way
        let ours = marked(w);
        if b.show != ADMIN {
            mark(w, None);
        }
        if b.show == AS_IT_IS || b.show == ADMIN {
            continue;
        }
        corners(w, None);
        restyle(w, b.style, false);
        let show = match b.show as i32 {
            // closed to the tray: it must not open by itself
            _ if !shown(w) => SW_HIDE,
            _ if !ours && minimised(w) => SW_SHOWMINNOACTIVE,
            SW_SHOWMAXIMIZED => SW_SHOWMAXIMIZED,
            _ => SW_SHOWNOACTIVATE,
        };
        let [left, top, right, bottom] = b.normal;
        let p = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            flags: WPF_ASYNCWINDOWPLACEMENT,
            showCmd: show as u32,
            rcNormalPosition: RECT { left, top, right, bottom },
            ..unsafe { zeroed() }
        };
        unsafe { SetWindowPlacement(h(w), &p) };
    }
    let _ = std::fs::remove_file(file());
}

/// What a copy that was killed has left behind.
pub fn from_file(cloak: &mut Cloak) {
    give_back(&read(), cloak);
}

/// The guard: waits for the window manager to end.
pub fn guard(of: u32) {
    unsafe {
        let p = OpenProcess(PROCESS_SYNCHRONIZE, 0, of);
        if !p.is_null() {
            WaitForSingleObject(p, INFINITE);
            CloseHandle(p);
        } else if GetLastError() != ERROR_INVALID_PARAMETER {
            return;
        } // or it has ended already, and its windows wait
    }
    if file().is_file() {
        from_file(&mut Cloak::new());
    }
}

/// Starts the guard unless it runs. Without one nothing may be hidden.
pub fn guarded(child: &mut Option<Child>) -> bool {
    if child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
        return true;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    *child = Command::new(exe).args(["--guard", &std::process::id().to_string()]).spawn().ok();
    child.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_file_reads_back() {
        let b = Before { pid: 7, show: 3, normal: [-10, 0, 500, 400], style: 0x94CF0000 };
        assert_eq!(parse("1234 7 3 -10 0 500 400 2496593920"), Some((1234, b)));
        assert_eq!(parse("1234 7 3 -10"), None);
        assert_eq!(parse("a b c d e f g h"), None);
    }
}
