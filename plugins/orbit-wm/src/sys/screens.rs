use std::mem::zeroed;
use std::ptr::{null, null_mut};

use orbit_wm::core::geom::Rect;
use orbit_wm::core::monitors::Monitor;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

use super::windows::h;

/// The screens, the main one first.
pub fn all() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> i32 {
        unsafe { (*(l as *mut Vec<HMONITOR>)).push(m) };
        1
    }
    let mut found: Vec<HMONITOR> = vec![];
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &mut found as *mut _ as LPARAM) };
    let mut v: Vec<(bool, Monitor)> = found.into_iter().filter_map(|m| unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        let (mut dpi, mut same) = (96, 96);
        let dpi = if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) >= 0 { dpi.max(96) } else { 96 };
        let r = |r: RECT| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
        let known = GetMonitorInfoW(m, &mut i) != 0;
        let one = Monitor { id: m as isize, full: r(i.rcMonitor), work: r(i.rcWork), dpi: dpi as i32, shown: String::new() };
        known.then_some((i.dwFlags & MONITORINFOF_PRIMARY == 0, one))
    }).collect();
    v.sort_by_key(|m| (m.0, m.1.full.x));
    v.into_iter().map(|m| m.1).collect()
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
