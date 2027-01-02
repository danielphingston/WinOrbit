use std::mem::zeroed;
use std::ptr::{null, null_mut};

use orbit_wm::core::geom::Rect;
use orbit_wm::core::monitors::Monitor;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetPropW, GetWindowRect, MONITORINFOF_PRIMARY,
};

use super::wide;
use super::windows::h;

/// The screens, the main one first.
pub fn all() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> i32 {
        unsafe { (*(l as *mut Vec<HMONITOR>)).push(m) };
        1
    }
    let mut found: Vec<HMONITOR> = vec![];
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &mut found as *mut _ as LPARAM) };
    let trays = if winorbit_hides_taskbar() { taskbar_rects() } else { vec![] };
    let mut v: Vec<(bool, Monitor)> = found.into_iter().filter_map(|m| unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        let (mut dpi, mut same) = (96, 96);
        let dpi = if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) >= 0 { dpi.max(96) } else { 96 };
        let r = |r: RECT| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
        let known = GetMonitorInfoW(m, &mut i) != 0;
        let full = r(i.rcMonitor);
        let work = r(i.rcWork);
        let reclaimed = trays.iter().fold(work, |w, &t| reclaim_taskbar(full, w, t));
        let work_no_bar = (reclaimed != work).then_some(reclaimed);
        let one = Monitor { id: m as isize, full, work, work_no_bar, dpi: dpi as i32, shown: String::new() };
        known.then_some((i.dwFlags & MONITORINFOF_PRIMARY == 0, one))
    }).collect();
    v.sort_by_key(|m| (m.0, m.1.full.x));
    v.into_iter().map(|m| m.1).collect()
}

/// True when WinOrbit hides Explorer's taskbar on Workspaces 2+ via `SW_HIDE` without changing `SPI_SETWORKAREA`.
fn winorbit_hides_taskbar() -> bool {
    unsafe {
        let map = FindWindowW(wide("WinOrbitMap").as_ptr(), null());
        !map.is_null() && GetPropW(map, wide("WinOrbitTaskbarWs1").as_ptr()) as usize == 1
    }
}

/// Rectangles of Explorer's primary and secondary taskbars (even while `SW_HIDE`).
fn taskbar_rects() -> Vec<Rect> {
    let mut out = vec![];
    for cls in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let name = wide(cls);
        let mut last: HWND = null_mut();
        loop {
            let w = unsafe { FindWindowExW(null_mut(), last, name.as_ptr(), null()) };
            if w.is_null() {
                break;
            }
            let mut r: RECT = unsafe { zeroed() };
            if unsafe { GetWindowRect(w, &mut r) } != 0 {
                out.push(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top));
            }
            last = w;
        }
    }
    out
}

/// Extends a monitor's work area across a taskbar docked to one of its edges while preserving other bars (e.g. a top dock).
fn reclaim_taskbar(full: Rect, mut work: Rect, tray: Rect) -> Rect {
    if tray.w <= 0 || tray.h <= 0 || tray.right() <= full.x || tray.x >= full.right() || tray.bottom() <= full.y || tray.y >= full.bottom() {
        return work;
    }
    let horiz = tray.w >= full.w * 9 / 10 && tray.h <= full.h / 4;
    let vert = tray.h >= full.h * 9 / 10 && tray.w <= full.w / 4;
    if horiz && (tray.bottom() - full.bottom()).abs() <= 4 && (work.bottom() - tray.y).abs() <= 4 {
        work.h = full.bottom() - work.y;
    } else if horiz && (tray.y - full.y).abs() <= 4 && (work.y - tray.bottom()).abs() <= 4 {
        let b = work.bottom();
        work.y = full.y;
        work.h = b - full.y;
    } else if vert && (tray.x - full.x).abs() <= 4 && (work.x - tray.right()).abs() <= 4 {
        let r = work.right();
        work.x = full.x;
        work.w = r - full.x;
    } else if vert && (tray.right() - full.right()).abs() <= 4 && (work.right() - tray.x).abs() <= 4 {
        work.w = full.right() - work.x;
    }
    work
}

/// The whole screen that a window is on.
pub fn full(w: Win) -> Option<Rect> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..unsafe { zeroed() } };
    let known = unsafe { GetMonitorInfoW(of(w) as HMONITOR, &mut i) } != 0;
    let r = i.rcMonitor;
    known.then(|| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

pub fn of(w: Win) -> isize {
    unsafe { MonitorFromWindow(h(w), MONITOR_DEFAULTTONEAREST) as isize }
}

#[cfg(test)]
mod tests {
    use super::reclaim_taskbar;
    use orbit_wm::core::geom::Rect;

    #[test]
    fn reclaims_hidden_taskbar_edge_while_keeping_top_dock() {
        let full = Rect::new(0, 0, 2560, 1440);
        let work = Rect::new(0, 24, 2560, 1368); // 24px top dock + 48px bottom taskbar
        let tray = Rect::new(0, 1392, 2560, 48);
        assert_eq!(reclaim_taskbar(full, work, tray), Rect::new(0, 24, 2560, 1416));
        // Secondary monitor's taskbar does not affect primary monitor.
        let other_tray = Rect::new(2560, 1032, 1920, 48);
        assert_eq!(reclaim_taskbar(full, work, other_tray), work);
        // Left-docked taskbar reclaims left edge without disturbing top dock.
        let left_work = Rect::new(60, 24, 2500, 1416);
        let left_tray = Rect::new(0, 0, 60, 1440);
        assert_eq!(reclaim_taskbar(full, left_work, left_tray), Rect::new(0, 24, 2560, 1416));
    }
}
