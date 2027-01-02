//! Looking at the windows of other programs, and moving them.
use std::collections::HashSet;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use orbit_wm::core::geom::Rect;
use orbit_wm::core::rules::About;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub use super::notes::{label, mark, mark_admin, marked, set_on_desktop};
use super::{from_wide, screens, wide};

/// What a new window is to us.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sort {
    Tile,
    Floating,
    /// Fills the screen by itself (games): hidden with its workspace, else left alone.
    Whole,
    /// Out-of-reach (admin) window: pinned to Desktop Workspace 1, only cloaked/uncloaked.
    Desktop,
    No,
}

pub fn h(w: Win) -> HWND { w as HWND }

pub fn all() -> Vec<Win> {
    unsafe extern "system" fn each(w: HWND, l: LPARAM) -> i32 {
        unsafe { (*(l as *mut Vec<Win>)).push(w as Win) };
        1
    }
    let mut v: Vec<Win> = vec![];
    unsafe { EnumWindows(Some(each), &mut v as *mut _ as LPARAM) };
    v
}

pub fn pid(w: Win) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h(w), &mut pid) };
    pid
}

pub fn cloaked(w: Win) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h(w), DWMWA_CLOAKED as u32, &mut c as *mut u32 as _, 4) };
    c != 0
}

pub fn exists(w: Win) -> bool {
    unsafe { IsWindow(h(w)) != 0 }
}

pub fn shown(w: Win) -> bool {
    unsafe { IsWindowVisible(h(w)) != 0 }
}

pub fn minimised(w: Win) -> bool {
    unsafe { IsIconic(h(w)) != 0 }
}

pub fn maximised(w: Win) -> bool {
    unsafe { IsZoomed(h(w)) != 0 }
}

/// Whether nothing of this screen is left beside it.
pub fn covers(w: Win, full: &Rect) -> bool {
    frame(w).is_some_and(|f| f.covers(full))
}

/// Whether a window that is not in `ours` and fills the screen, as a game does, lies above this one.
pub fn buried(w: Win, ours: &HashSet<Win>) -> bool {
    let Some(at) = frame(w) else { return false };
    let mon = screens::of(w);
    let mut up = h(w);
    // the order can change on the way, so not without an end
    for _ in 0..2000 {
        up = unsafe { GetWindow(up, GW_HWNDPREV) };
        let o = up as Win;
        if o == 0 {
            break;
        }
        let top = || unsafe { GetWindowLongW(up, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 };
        if !shown(o) || ours.contains(&o) || minimised(o) || top() || cloaked(o) {
            continue;
        }
        let Some(f) = frame(o).filter(|f| f.contains(at.middle())) else { continue };
        let large = maximised(o) || (screens::of(o) == mon && screens::full(o).is_some_and(|s| f.covers(&s)));
        if large {
            return true;
        }
    }
    false
}

/// The window under the pointer, or the one it is a part of.
pub fn under_pointer() -> Win {
    let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut p);
        GetAncestor(WindowFromPoint(p), GA_ROOT) as Win
    }
}

/// The window that a dialog, or a dialog of that, belongs to.
pub fn first_owner(w: Win) -> Win {
    unsafe { GetAncestor(h(w), GA_ROOTOWNER) as Win }
}

pub fn owner(w: Win) -> Win {
    unsafe { GetWindow(h(w), GW_OWNER) as Win }
}

fn to_rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The window as seen, without the invisible borders around it.
pub fn frame(w: Win) -> Option<Rect> {
    let mut r: RECT = unsafe { zeroed() };
    let got = unsafe { DwmGetWindowAttribute(h(w), DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut RECT as _, size_of::<RECT>() as u32) };
    if got >= 0 { Some(to_rect(r)) } else { outer(w) }
}

fn outer(w: Win) -> Option<Rect> {
    let mut r: RECT = unsafe { zeroed() };
    (unsafe { GetWindowRect(h(w), &mut r) } != 0).then(|| to_rect(r))
}

pub fn class(w: Win) -> String {
    let mut b = [0u16; 256];
    unsafe { GetClassNameW(h(w), b.as_mut_ptr(), b.len() as i32) };
    from_wide(&b)
}

pub fn title(w: Win) -> String {
    let mut b = [0u16; 512];
    // answered by Windows itself, so a program that hangs does not hold us up
    unsafe { InternalGetWindowText(h(w), b.as_mut_ptr(), b.len() as i32) };
    from_wide(&b)
}

/// Of the program of a window. Empty if it is not told, as by administrator windows.
pub fn path(w: Win) -> String {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid(w));
        if p.is_null() {
            return String::new();
        }
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, b.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok != 0 { from_wide(&b) } else { String::new() }
    }
}

pub fn about(w: Win) -> About {
    About { class: class(w), title: title(w), exe: path(w).rsplit('\\').next().unwrap_or("").to_string() }
}

/// The desktop, the taskbar and the like, and the windows of WinOrbit and WinRust, which place themselves.
const NEVER: [&str; 12] = [
    "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland", "ForegroundStaging", "ApplicationManager_DesktopShellWindow", "topbar", "WinOrbitMap",
    "WinOrbitHud",
];

/// Whether a window takes part, and as what. `screen` is the whole screen it is on.
pub fn sort(w: Win, screen: Rect) -> Sort {
    let (style, ex) = unsafe { (GetWindowLongW(h(w), GWL_STYLE) as u32, GetWindowLongW(h(w), GWL_EXSTYLE) as u32) };
    if !shown(w) || minimised(w) || cloaked(w) || pid(w) == std::process::id() {
        return Sort::No;
    }
    let app = ex & WS_EX_APPWINDOW != 0;
    if ex & (WS_EX_TOPMOST | WS_EX_NOACTIVATE) != 0 || (ex & WS_EX_TOOLWINDOW != 0 && !app) || style & WS_CHILD != 0 {
        return Sort::No;
    }
    let framed = style & WS_CAPTION == WS_CAPTION || style & WS_THICKFRAME != 0;
    let Some(f) = frame(w).filter(|f| f.w >= 40 && f.h >= 40) else { return Sort::No };
    let whole = f.inset(-1).covers(&screen) && !(framed && maximised(w));
    // no frame at all: splash screens and overlays. Those that clicks go through can fill the screen, too
    if !(framed || whole) || (whole && ex & WS_EX_TRANSPARENT != 0) || title(w).is_empty() {
        return Sort::No;
    }
    let cls = class(w);
    if NEVER.contains(&cls.as_str()) || unsafe { IsHungAppWindow(h(w)) } != 0 { return Sort::No; }
    if out_of_reach(w) { return Sort::Desktop; }
    if drop_down(w, &cls) { return Sort::No; }
    if whole {
        return Sort::Whole;
    }
    // what cannot be maximised is not made to fill a tile either, as the popups of browser extensions
    let fixed = style & WS_THICKFRAME == 0 || style & WS_MAXIMIZEBOX == 0;
    let dialog = cls == "#32770" || owner(w) != 0 || fixed;
    if dialog { Sort::Floating } else { Sort::Tile }
}

/// The drop-down terminal (Win+`): a window like any other of Windows Terminal, except that only its lower edge can be dragged.
fn drop_down(w: Win, cls: &str) -> bool {
    let Some(r) = outer(w).filter(|_| cls == "CASCADIA_HOSTING_WINDOW_CLASS" && !maximised(w)) else { return false };
    let (x, y) = (r.x + 3, r.y + r.h / 2);
    let at = (y as u16 as isize) << 16 | x as u16 as isize;
    let mut hit = 0;
    unsafe { SendMessageTimeoutW(h(w), WM_NCHITTEST, 0, at, SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, &mut hit) != 0 && hit == HTCLIENT as usize }
}

/// Whether Windows keeps our messages from it, as it runs with administrator rights: then we could not move it either.
fn out_of_reach(w: Win) -> bool {
    static PROBE: OnceLock<u32> = OnceLock::new();
    let probe = *PROBE.get_or_init(|| unsafe { RegisterWindowMessageW(wide("OrbitWmReach").as_ptr()) });
    unsafe { PostMessageW(h(w), probe, 0, 0) == 0 }
}

/// Whether the program has got to all that was sent to the window before.
pub fn answers(w: Win) -> bool {
    let mut got = 0;
    unsafe { SendMessageTimeoutW(h(w), WM_NULL, 0, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, &mut got) != 0 }
}

/// Moves a window so that what is seen of it fills `to`.
pub fn place(w: Win, to: Rect) {
    let (Some(o), Some(f)) = (outer(w), frame(w)) else { return };
    // read while it moves, the two can be a step apart
    let side = |d: i32| d.clamp(0, 32);
    let (l, t) = (side(f.x - o.x), side(f.y - o.y));
    let (r, b) = (side(o.right() - f.right()), side(o.bottom() - f.bottom()));
    let how = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
    unsafe { SetWindowPos(h(w), null_mut(), to.x - l, to.y - t, to.w + l + r, to.h + t + b, how) };
}

/// Out of the maximised state, without giving it the focus.
pub fn unmaximise(w: Win) {
    unsafe { ShowWindowAsync(h(w), SW_SHOWNOACTIVATE) };
}

/// Right below another window, or above all others for 0. Without the focus.
pub fn stack(w: Win, below: Win) {
    unsafe { SetWindowPos(h(w), h(below), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}

pub fn close(w: Win) {
    unsafe { PostMessageW(h(w), WM_CLOSE, 0, 0) };
}

const TITLED: u32 = WS_CAPTION | WS_THICKFRAME;

/// Whether WinOrbit's map is over the windows. As the desktop it is below them.
pub fn map_is_open() -> bool {
    unsafe {
        let map = FindWindowW(wide("WinOrbitMap").as_ptr(), null());
        !map.is_null() && IsWindowVisible(map) != 0 && GetWindowLongW(map, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
    }
}

pub fn style(w: Win) -> u32 {
    unsafe { GetWindowLongW(h(w), GWL_STYLE) as u32 }
}

/// Whether Windows draws the title bar of this window. Browsers, terminals and many new programs draw their own, inside the
/// window, where nobody else can take it off.
pub fn titled(w: Win) -> bool {
    if style(w) & WS_CAPTION != WS_CAPTION {
        return false;
    }
    let mut p = POINT { x: 0, y: 0 };
    let dpi = unsafe { GetDpiForWindow(h(w)) }.max(96) as i32;
    let known = unsafe { ClientToScreen(h(w), &mut p) } != 0;
    known && frame(w).is_some_and(|f| p.y - f.y >= 20 * dpi / 96)
}

/// Takes the title bar off, with the frame, as Windows would leave a strip of it on top; or puts back what `was` had of them.
pub fn restyle(w: Win, was: u32, bare: bool) {
    let now = style(w);
    let new = now & !TITLED | if bare { 0 } else { was & TITLED };
    if new != now && unsafe { IsHungAppWindow(h(w)) } == 0 {
        let how = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        unsafe {
            SetWindowLongW(h(w), GWL_STYLE, new as i32);
            SetWindowPos(h(w), null_mut(), 0, 0, 0, 0, how);
        }
    }
}

/// Rounded or square corners; None: as Windows would have them.
pub fn corners(w: Win, round: Option<bool>) {
    let how = match round {
        None => DWMWCP_DEFAULT,
        Some(true) => DWMWCP_ROUND,
        Some(false) => DWMWCP_DONOTROUND,
    };
    unsafe { DwmSetWindowAttribute(h(w), DWMWA_WINDOW_CORNER_PREFERENCE as u32, &how as *const _ as _, 4) };
}
