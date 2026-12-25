//! Top-level window list, activation, and live DWM thumbnails.
use std::collections::HashMap;
use std::sync::Arc;

use orbit_core::R;
use windows::core::PWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{from_wide, wide};

#[derive(Debug, Clone, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    pub app: Arc<str>,
    pub exe: Arc<str>,
    /// Visible frame in virtual-screen pixels (restored size when minimised).
    pub rect: R,
    pub minimized: bool,
}

fn h(raw: isize) -> HWND {
    HWND(raw as _)
}

/// Caches the per-process lookups, which are the expensive part of listing windows.
#[derive(Default)]
pub struct WindowList {
    apps: HashMap<u32, (Arc<str>, Arc<str>)>,
}

impl WindowList {
    /// Windows that belong in a task switcher, most recently used first.
    pub fn list(&mut self) -> Vec<Win> {
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            (*(l.0 as *mut Vec<HWND>)).push(h);
            TRUE
        }
        let mut all: Vec<HWND> = vec![];
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
        }
        let out: Vec<Win> = all.into_iter().filter_map(|h| self.describe(h)).collect();
        if self.apps.len() > 400 {
            self.apps.clear();
        }
        out
    }

    fn describe(&mut self, hwnd: HWND) -> Option<Win> {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return None;
            }
            let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
            let forced = ex.contains(WS_EX_APPWINDOW);
            let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            if !forced && (owned || ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE)) {
                return None;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            if cloaked != 0 {
                return None;
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf);
            if n == 0 {
                return None;
            }
            let title = String::from_utf16_lossy(&buf[..n as usize]);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == GetCurrentProcessId() {
                return None;
            }
            let (app, exe) = self.app_of(hwnd, pid);
            let minimized = IsIconic(hwnd).as_bool();
            let rect = if minimized { restored_rect(hwnd) } else { frame_rect(hwnd) }?;
            (rect.w >= 40.0 && rect.h >= 40.0).then_some(Win { hwnd: hwnd.0 as isize, title, app, exe, rect, minimized })
        }
    }

    fn app_of(&mut self, hwnd: HWND, pid: u32) -> (Arc<str>, Arc<str>) {
        if let Some(a) = self.apps.get(&pid) {
            return a.clone();
        }
        let exe = exe_path(pid).unwrap_or_default();
        if exe.ends_with("ApplicationFrameHost.exe") {
            // Store apps: the real process owns a child window of the frame. Not cached, since
            // one host process serves every such app.
            unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
                let (host, found) = &mut *(l.0 as *mut (u32, u32));
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != *host {
                    *found = pid;
                    return FALSE;
                }
                TRUE
            }
            let mut st = (pid, 0u32);
            unsafe {
                let _ = EnumChildWindows(hwnd, Some(each), LPARAM(&mut st as *mut _ as isize));
            }
            if st.1 != 0 {
                return self.app_of(hwnd, st.1);
            }
        }
        let stem = exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe");
        let name = file_description(&exe).unwrap_or_else(|| stem.to_string());
        let v: (Arc<str>, Arc<str>) = (name.into(), exe.into());
        self.apps.insert(pid, v.clone());
        v
    }
}

fn to_r(r: RECT) -> R {
    R::new(r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64)
}

/// The frame as drawn, without the invisible resize borders.
pub fn frame_rect(hwnd: HWND) -> Option<R> {
    let mut r = RECT::default();
    unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).ok()?;
    }
    Some(to_r(r))
}

/// The whole window including its invisible borders.
pub fn outer_rect(hwnd: HWND) -> Option<R> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).ok()? };
    Some(to_r(r))
}

fn restored_rect(hwnd: HWND) -> Option<R> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(hwnd, &mut p).ok()? };
    if p.flags.contains(WPF_RESTORETOMAXIMIZED) {
        return Some(monitor_rects(hwnd).1);
    }
    Some(to_r(p.rcNormalPosition))
}

/// (whole monitor, work area) of the monitor showing `hwnd`.
pub fn monitor_rects(hwnd: HWND) -> (R, R) {
    monitor_at(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) })
}

pub fn monitor_at(m: HMONITOR) -> (R, R) {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(m, &mut mi);
    }
    (to_r(mi.rcMonitor), to_r(mi.rcWork))
}

fn exe_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// "Visual Studio Code" rather than "Code".
fn file_description(exe: &str) -> Option<String> {
    let path = wide(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(path.p(), None);
        if n == 0 {
            return None;
        }
        let mut data = vec![0u8; n as usize];
        GetFileVersionInfoW(path.p(), 0, n, data.as_mut_ptr() as _).ok()?;
        let query = |key: &str| {
            let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
            let ok = VerQueryValueW(data.as_ptr() as _, wide(key).p(), &mut p, &mut len).as_bool();
            (ok && len > 0 && !p.is_null()).then_some((p, len as usize))
        };
        let (p, len) = query(r"\VarFileInfo\Translation")?;
        if len < 4 {
            return None;
        }
        let t = std::slice::from_raw_parts(p as *const u16, 2);
        let (p, len) = query(&format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", t[0], t[1]))?;
        let s = from_wide(std::slice::from_raw_parts(p as *const u16, len));
        let s = s.trim();
        (!s.is_empty() && s.len() < 60).then(|| s.trim_end_matches(".exe").to_string())
    }
}

/// Brings a window to the front. Call [`super::hook::nudge`] first when we are not foreground.
pub fn activate(raw: isize) {
    unsafe {
        if IsIconic(h(raw)).as_bool() {
            let _ = ShowWindowAsync(h(raw), SW_RESTORE);
        }
        if !SetForegroundWindow(h(raw)).as_bool() {
            super::hook::nudge();
            let _ = SetForegroundWindow(h(raw));
        }
    }
}

pub fn close(raw: isize) {
    unsafe {
        let _ = PostMessageW(h(raw), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Live previews composited by DWM on top of our window: no capture, no copies.
pub struct Thumbs {
    dest: HWND,
    live: HashMap<(isize, bool), Thumb>,
}

struct Thumb {
    id: isize,
    shown: Option<(RECT, u8)>,
}

pub struct ThumbReq {
    pub hwnd: isize,
    pub rect: R,
    pub alpha: f64,
    /// The second preview of a window, in its place beside home.
    pub dock: bool,
}

impl Thumbs {
    pub fn new(dest: HWND) -> Self {
        Self { dest, live: HashMap::new() }
    }

    /// Makes exactly `want` visible. Unchanged thumbnails are not touched.
    pub fn sync(&mut self, want: &[ThumbReq]) {
        for q in want {
            let t = self.live.entry((q.hwnd, q.dock)).or_insert_with(|| Thumb {
                id: unsafe { DwmRegisterThumbnail(self.dest, h(q.hwnd)) }.unwrap_or(0),
                shown: None,
            });
            let rc = RECT {
                left: q.rect.x.round() as i32,
                top: q.rect.y.round() as i32,
                right: q.rect.right().round() as i32,
                bottom: q.rect.bottom().round() as i32,
            };
            let state = Some((rc, (q.alpha.clamp(0.0, 1.0) * 255.0) as u8));
            if t.id != 0 && t.shown != state {
                t.shown = state;
                set(t.id, state);
            }
        }
        self.live.retain(|(hwnd, dock), t| {
            if want.iter().any(|q| q.hwnd == *hwnd && q.dock == *dock) {
                return true;
            }
            if t.shown.take().is_some() {
                set(t.id, None);
            }
            let alive = unsafe { IsWindow(h(*hwnd)).as_bool() };
            if !alive && t.id != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(t.id);
                }
            }
            alive
        });
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        for t in self.live.values().filter(|t| t.id != 0) {
            unsafe {
                let _ = DwmUnregisterThumbnail(t.id);
            }
        }
    }
}

fn set(id: isize, state: Option<(RECT, u8)>) {
    let mut p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE, fVisible: FALSE, ..Default::default() };
    if let Some((rc, opacity)) = state {
        p.dwFlags |= DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY;
        p.rcDestination = rc;
        p.opacity = opacity;
        p.fVisible = TRUE;
    }
    unsafe {
        let _ = DwmUpdateThumbnailProperties(id, &p);
    }
}
