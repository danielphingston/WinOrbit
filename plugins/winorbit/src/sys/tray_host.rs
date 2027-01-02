//! Native system-tray icon collector when WinOrbit hides Windows' taskbar without `topbar`.
//! Hosts a hidden topmost `Shell_TrayWnd` that receives `Shell_NotifyIcon` (`WM_COPYDATA`) updates
//! from background apps and hands them cleanly back to Explorer via `TaskbarCreated` on shutdown.
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;

use windows::core::{w, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::sys::gfx::Pixels;
use crate::sys::shell::icon_to_pixels;

/// Snapshot of one background tray icon ready for the HUD popup.
pub struct TrayItem {
    pub hwnd: isize,
    pub uid: u32,
    pub tip: String,
    pub pixels: Option<Pixels>,
}

struct Slot {
    hwnd: isize,
    uid: u32,
    guid: [u8; 16],
    pid: u32,
    cb: u32,
    ver: u32,
    hidden: bool,
    tip: String,
    key: String,
    icon: isize,
}

const TRAY_DATA: usize = 964;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static HOST: AtomicIsize = AtomicIsize::new(0);
static SLOTS: Mutex<Vec<Slot>> = Mutex::new(Vec::new());
static ANCHOR: Mutex<(i32, i32)> = Mutex::new((0, 0));
static LAST_CLICK: Mutex<(isize, u32, u32)> = Mutex::new((0, 0, 0));

pub fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// Starts or stops the tray collector. Only runs while WinOrbit hides Explorer's taskbar without `topbar`.
pub fn sync(want: bool) {
    if want && !ACTIVE.swap(true, Relaxed) {
        std::thread::Builder::new().name("winorbit-tray-host".into()).spawn(run_thread).ok();
    } else if !want && ACTIVE.swap(false, Relaxed) {
        let h = HOST.swap(0, Relaxed);
        if h != 0 {
            unsafe { let _ = PostMessageW(HWND(h as _), WM_CLOSE, WPARAM(0), LPARAM(0)); }
            for _ in 0..20 {
                if !unsafe { IsWindow(HWND(h as _)) }.as_bool() { break; }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
}

/// Cleanly releases `Shell_TrayWnd` on shutdown so Explorer reclaims all tray icons.
pub fn stop() {
    sync(false);
}

fn run_thread() {
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { ACTIVE.store(false, Relaxed); return; };
        let inst: HINSTANCE = inst.into();
        let cls = w!("Shell_TrayWnd");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: cls, ..Default::default() });
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            cls, None, WS_POPUP, 0, 0, 0, 0, None, None, inst, None,
        ) else {
            ACTIVE.store(false, Relaxed);
            return;
        };
        HOST.store(hwnd.0 as isize, Relaxed);
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        let _ = SetPropW(hwnd, w!("TaskbandHWND"), HANDLE(hwnd.0));
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        announce();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        HOST.store(0, Relaxed);
        clear_slots();
        announce();
    }
}

fn announce() {
    unsafe {
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        if msg != 0 { let _ = PostMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0)); }
    }
}

fn clear_slots() {
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    for s in slots.drain(..) {
        if s.icon != 0 { unsafe { let _ = DestroyIcon(HICON(s.icon as _)); } }
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COPYDATA => {
            let cds = &*(l.0 as *const COPYDATASTRUCT);
            if !cds.lpData.is_null() && cds.cbData > 0 {
                let d = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                match cds.dwData {
                    1 => return LRESULT(handle_notify(d) as isize),
                    3 => return LRESULT(handle_rect_query(d)),
                    _ => {}
                }
            }
            return LRESULT(0);
        }
        WM_CLOSE => { let _ = DestroyWindow(h); return LRESULT(0); }
        WM_DESTROY => { PostQuitMessage(0); return LRESULT(0); }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

fn handle_rect_query(d: &[u8]) -> isize {
    if d.len() < 8 { return 0; }
    let op = u32::from_le_bytes(d[4..8].try_into().unwrap());
    let (ax, ay) = *ANCHOR.lock().unwrap_or_else(|e| e.into_inner());
    match op {
        1 => ((ax as u16 as u32) | ((ay as u16 as u32) << 16)) as isize,
        2 => (24u32 | (24u32 << 16)) as isize,
        _ => 0,
    }
}

/// Explorer's built-in volume, network and power icons (WinOrbit draws those itself).
fn own_icon(guid: &[u8; 16]) -> bool {
    matches!(guid[0], 0x73..=0x75)
        && guid[1..] == [0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C]
}

unsafe fn window_pid(h: HWND) -> u32 {
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, Some(&mut pid));
    pid
}

unsafe fn exe_name(h: HWND) -> String {
    let pid = window_pid(h);
    if pid == 0 { return String::new(); }
    let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
    let _ = CloseHandle(proc);
    if !ok { return String::new(); }
    String::from_utf16_lossy(&buf[..len as usize]).rsplit('\\').next().unwrap_or("").to_lowercase()
}

fn tip_text(d: &[u8]) -> String {
    let w: Vec<u16> = d[32..288].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&w)
}

unsafe fn handle_notify(d: &[u8]) -> i32 {
    if d.len() < TRAY_DATA { return 0; }
    let u = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    let (op, uid, flags) = (u(4), u(16), u(20));
    let h = HWND(u(12) as i32 as isize as _);
    let guid: [u8; 16] = if flags & 0x20 != 0 { d[944..960].try_into().unwrap() } else { [0; 16] };
    if op == 0 && h.is_invalid() { return 0; }
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    let pos = if guid != [0; 16] {
        slots.iter().position(|x| x.guid == guid)
    } else {
        slots.iter().position(|x| x.hwnd == h.0 as isize && x.uid == uid && x.guid == guid)
    };
    match (op, pos) {
        (2, Some(i)) => {
            let s = slots.remove(i);
            if s.icon != 0 { let _ = DestroyIcon(HICON(s.icon as _)); }
            1
        }
        (2, None) => 1,
        (4, Some(i)) => { slots[i].ver = u(808); 1 }
        (0 | 1, _) => {
            let i = match pos {
                Some(i) => i,
                None if op == 1 => return 0,
                None => {
                    let key = exe_name(h);
                    if (key == "explorer.exe" && own_icon(&guid)) || key == "winorbit.exe" || key == "topbar.exe" {
                        return 1;
                    }
                    let pid = window_pid(h);
                    slots.push(Slot { hwnd: h.0 as isize, uid, guid, pid, cb: 0, ver: 0, hidden: false, tip: String::new(), key, icon: 0 });
                    slots.len() - 1
                }
            };
            let s = &mut slots[i];
            if !h.is_invalid() { (s.hwnd, s.uid) = (h.0 as isize, uid); }
            if flags & 1 != 0 { s.cb = u(24); }
            if flags & 2 != 0 {
                let raw = HICON(u(28) as i32 as isize as _);
                let next = if raw.is_invalid() { 0 } else { CopyIcon(raw).map(|c| c.0 as isize).unwrap_or(0) };
                if raw.is_invalid() || next != 0 {
                    if s.icon != 0 { let _ = DestroyIcon(HICON(s.icon as _)); }
                    s.icon = next;
                }
            }
            if flags & 4 != 0 { s.tip = tip_text(d); }
            if flags & 8 != 0 && u(292) & 1 != 0 { s.hidden = u(288) & 1 != 0; }
            1
        }
        _ => 1,
    }
}

/// Returns all currently live, visible tray icons with 32x32 premultiplied BGRA bitmaps.
pub fn snapshot(anchor: Option<(i32, i32)>) -> Vec<TrayItem> {
    if let Some(a) = anchor { *ANCHOR.lock().unwrap_or_else(|e| e.into_inner()) = a; }
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    slots.retain(|s| {
        let alive = s.hwnd != 0 && unsafe { IsWindow(HWND(s.hwnd as _)) }.as_bool();
        if !alive && s.icon != 0 { unsafe { let _ = DestroyIcon(HICON(s.icon as _)); } }
        alive
    });
    slots
        .iter()
        .filter(|s| !s.hidden)
        .map(|s| {
            let tip = if !s.tip.is_empty() { s.tip.clone() } else { s.key.trim_end_matches(".exe").to_string() };
            let pixels = (s.icon != 0).then(|| icon_to_pixels(HICON(s.icon as _), 32)).flatten();
            TrayItem { hwnd: s.hwnd, uid: s.uid, tip, pixels }
        })
        .collect()
}

/// Sends a left- or right-click to the owning app using the exact Windows Explorer tray protocol.
pub fn click(hwnd: isize, uid: u32, left: bool, screen_pos: (i32, i32)) {
    let info = SLOTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|s| s.hwnd == hwnd && s.uid == uid)
        .map(|s| (s.pid, s.cb, s.ver));
    let Some((pid, cb, ver)) = info.filter(|x| x.1 != 0) else { return };
    unsafe {
        if pid != 0 { let _ = AllowSetForegroundWindow(pid); }
        let post = |ev: u32| {
            let target = HWND(hwnd as _);
            if ver >= 4 {
                let w = (screen_pos.0 as u16 as usize) | ((screen_pos.1 as u16 as usize) << 16);
                let _ = PostMessageW(target, cb, WPARAM(w), LPARAM((ev | ((uid & 0xffff) << 16)) as isize));
            } else {
                let _ = PostMessageW(target, cb, WPARAM(uid as usize), LPARAM(ev as isize));
            }
        };
        let now = GetTickCount();
        let dbl = if left {
            let mut prev = LAST_CLICK.lock().unwrap_or_else(|e| e.into_inner());
            let hit = (prev.0, prev.1) == (hwnd, uid) && now.wrapping_sub(prev.2) <= GetDoubleClickTime();
            *prev = if hit { (0, 0, 0) } else { (hwnd, uid, now) };
            hit
        } else {
            false
        };
        if left {
            post(WM_LBUTTONDOWN);
            post(WM_LBUTTONUP);
            if ver >= 3 { post(0x400); } // NIN_SELECT
            if dbl { post(WM_LBUTTONDBLCLK); }
        } else {
            post(WM_RBUTTONDOWN);
            post(WM_RBUTTONUP);
            if ver >= 3 { post(WM_CONTEXTMENU); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_explorers_own_status_icon_guids() {
        let vol = [0x73, 0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C];
        let other = [0x01; 16];
        assert!(own_icon(&vol));
        assert!(!own_icon(&other));
    }
}
