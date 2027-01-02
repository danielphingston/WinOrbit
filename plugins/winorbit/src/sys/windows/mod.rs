//! Top-level window list, activation, and live DWM thumbnails.
mod awake;
mod front;
mod thumbs;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use orbit_core::R;
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::DataExchange::GlobalGetAtomNameW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{from_wide, wide};
pub use awake::Awake;
pub use front::{activate, close, full_screen_in_front, is_fullscreen_window, maximised, take, to_front};
pub use thumbs::{is_flat, ThumbReq, Thumbs};

#[derive(Debug, Clone, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    pub app: Arc<str>,
    pub exe: Arc<str>,
    /// Visible frame in virtual-screen pixels (restored size when minimised).
    pub rect: R,
    pub minimized: bool,
    /// While orbit-wm tiles it.
    pub space: Option<Space>,
}

/// A workspace of orbit-wm.
#[derive(Debug, Clone, PartialEq)]
pub struct Space {
    pub name: Arc<str>,
    /// It is on the screen now.
    pub shown: bool,
    /// The whole monitor it is on.
    pub screen: R,
    /// For a tab: where its title is, and whether it is the one in front. For a window without room: where its icon is.
    pub tab: Option<(R, bool)>,
    /// Placed onto Workspace 1 as an unmanaged fallback (admin/topmost/orphaned window).
    pub fallback: bool,
}

impl Win {
    /// The place on the screen that stands for it on its workspace: for a tab behind others only the title, for one without room its icon.
    pub fn seen(&self) -> R {
        self.space.as_ref().and_then(|s| s.tab).filter(|t| !t.1).map_or(self.rect, |t| t.0)
    }
}

fn h(raw: isize) -> HWND { HWND(raw as _) }

/// Caches the per-process lookups, which are the expensive part of listing windows.
#[derive(Default)]
pub struct WindowList {
    /// By window and process: Windows reuses process ids, so one alone can name a closed app.
    apps: HashMap<(isize, u32), (Arc<str>, Arc<str>)>,
}

impl WindowList {
    /// Windows that belong in a task switcher, most recently used first.
    pub fn list(&mut self, desktop_ws1: bool) -> Vec<Win> {
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            (*(l.0 as *mut Vec<HWND>)).push(h);
            TRUE
        }
        let mut all: Vec<HWND> = vec![];
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
        }
        let tiling_on = super::tiling::running();
        let on_ws1 = tiling_on && desktop_ws1 && super::tiling::on_workspace1() == Some(true);
        let out: Vec<Win> = all.iter().filter_map(|&h| self.describe(h, tiling_on, desktop_ws1, on_ws1)).collect();
        // Hidden windows keep their entry, so that showing one again costs nothing.
        let alive: HashSet<isize> = all.iter().map(|h| h.0 as isize).collect();
        self.apps.retain(|&(window, _), _| alive.contains(&window));
        out
    }

    fn describe(&mut self, hwnd: HWND, tiling_on: bool, desktop_ws1: bool, on_ws1: bool) -> Option<Win> {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return None;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            let mark = if tiling_on || cloaked != 0 { GetPropW(hwnd, w!("OrbitWmSpace")).0 as usize } else { 0 };
            let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
            let forced = ex.contains(WS_EX_APPWINDOW);
            let owner = GetWindow(hwnd, GW_OWNER).ok().filter(|o| !o.is_invalid());
            let skip_owned = owner.is_some_and(|o| !front::owned_shows(hwnd, o, mark != 0));
            if !forced && (skip_owned || ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE)) {
                return None;
            }
            let admin_ws1 = tiling_on && desktop_ws1 && mark == 0 && super::tiling::is_admin_on_ws1(hwnd);
            let space = if admin_ws1 { space_name(1, true) } else { space_name(mark, desktop_ws1) };
            if cloaked != 0 && space.is_none() {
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
            let space = match space {
                Some(name) => {
                    let tab = if admin_ws1 { None } else { unpacked(GetPropW(hwnd, w!("OrbitWmTab")).0 as u64) };
                    Some(Space { name, shown: cloaked == 0, screen: monitor_rects(hwnd).0, tab, fallback: admin_ws1 })
                }
                None if tiling_on && desktop_ws1 && !minimized => Some(Space {
                    name: "Workspace 1 · Desktop".into(),
                    shown: on_ws1 && cloaked == 0,
                    screen: monitor_rects(hwnd).0,
                    tab: None,
                    fallback: true,
                }),
                None => None,
            };
            let rect = if minimized { restored_rect(hwnd) } else { frame_rect(hwnd) }?;
            (rect.w >= 40.0 && rect.h >= 40.0).then_some(Win { hwnd: hwnd.0 as isize, title, app, exe, rect, minimized, space })
        }
    }

    fn app_of(&mut self, hwnd: HWND, pid: u32) -> (Arc<str>, Arc<str>) {
        let key = (hwnd.0 as isize, pid);
        if let Some(a) = self.apps.get(&key) {
            return a.clone();
        }
        let exe = exe_path(pid).unwrap_or_default();
        if exe.ends_with("ApplicationFrameHost.exe") {
            // Store apps: the real process owns a child window of the frame. One host process
            // serves every such app, so what is found is kept per window.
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
                let v = self.app_of(hwnd, st.1);
                self.apps.insert(key, v.clone());
                return v;
            }
        }
        let stem = exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe");
        let name = file_description(&exe).unwrap_or_else(|| stem.to_string());
        let v: (Arc<str>, Arc<str>) = (name.into(), exe.into());
        self.apps.insert(key, v.clone());
        v
    }
}

/// How orbit-wm notes the title of a tab: x, y, width and height, and whether it is in front.
fn unpacked(v: u64) -> Option<(R, bool)> {
    let at = |shift: u32| (v >> shift) as u16;
    let r = R::new(at(0) as i16 as f64, at(16) as i16 as f64, at(32) as f64, (at(48) & 0x7FFF) as f64);
    (v != 0 && r.w > 0.0 && r.h > 0.0).then_some((r, v >> 63 == 1))
}

/// orbit-wm marks its windows with the number of their workspace, or with an atom that holds its name.
fn space_name(mark: usize, desktop_ws1: bool) -> Option<Arc<str>> {
    match mark {
        0 => None,
        1 if desktop_ws1 => Some("Workspace 1 · Desktop".into()),
        1..1000 => Some(format!("Workspace {mark}").into()),
        0xC000..=0xFFFF => {
            let mut buf = [0u16; 256];
            let n = unsafe { GlobalGetAtomNameW(mark as u16, &mut buf) } as usize;
            Some(if n == 0 { "Other workspace".into() } else { String::from_utf16_lossy(&buf[..n]).into() })
        }
        _ => Some("Other workspace".into()),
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
    if unsafe { GetMonitorInfoW(m, &mut mi) }.as_bool() {
        (to_r(mi.rcMonitor), to_r(mi.rcWork))
    } else {
        let fallback = R::new(0.0, 0.0, 1920.0, 1080.0);
        (fallback, fallback)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_of_a_tab_is_read_as_orbit_wm_wrote_it() {
        // -1920, 35, 640 by 24
        let v = 0xF880 | 35 << 16 | 640 << 32 | 24 << 48;
        let r = R::new(-1920.0, 35.0, 640.0, 24.0);
        assert_eq!((unpacked(0), unpacked(v), unpacked(v | 1 << 63)), (None, Some((r, false)), Some((r, true))));
    }
}
