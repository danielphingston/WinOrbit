//! Native system-tray icon collector when WinOrbit hides Windows' taskbar without `topbar`.
//! Hosts a hidden topmost `Shell_TrayWnd` that receives `Shell_NotifyIcon` (`WM_COPYDATA`) updates
//! from background apps, mirrors them to Explorer's real `Shell_TrayWnd` so Workspace 1 keeps its
//! icons too, and hands them cleanly back to Explorer via `TaskbarCreated` on shutdown.
mod slots;

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use slots::{click, snapshot, TrayItem};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static HOST: AtomicIsize = AtomicIsize::new(0);
static ANCHOR: Mutex<(i32, i32)> = Mutex::new((0, 0));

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
        let band = explorer_tray(hwnd).map(|e| GetPropW(e, w!("TaskbandHWND"))).filter(|p| !p.is_invalid()).unwrap_or(HANDLE(hwnd.0));
        let _ = SetPropW(hwnd, w!("TaskbandHWND"), band);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        announce();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        HOST.store(0, Relaxed);
        slots::clear();
        announce();
    }
}

fn announce() {
    unsafe {
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        if msg != 0 { let _ = PostMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0)); }
    }
}

/// Finds Explorer's real `Shell_TrayWnd` (skipping our own hidden collector window).
unsafe fn explorer_tray(me: HWND) -> Option<HWND> {
    let mut last = HWND::default();
    while let Ok(h) = FindWindowExW(None, last, w!("Shell_TrayWnd"), PCWSTR::null()) {
        if h.is_invalid() { break; }
        if h != me { return Some(h); }
        last = h;
    }
    None
}

/// Forwards a taskbar/appbar message to Explorer's real `Shell_TrayWnd` without risking a deadlock.
unsafe fn forward(me: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
    let other = explorer_tray(me)?;
    let mut res = 0usize;
    let ok = SendMessageTimeoutW(other, m, w, l, SMTO_ABORTIFHUNG, 200, Some(&mut res));
    (ok.0 != 0).then_some(res as isize)
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        0x4EF => return LRESULT(forward(h, m, w, l).unwrap_or(0)), // SHQueryUserNotificationState
        WM_COPYDATA => {
            let cds = &*(l.0 as *const COPYDATASTRUCT);
            if !cds.lpData.is_null() && cds.cbData > 0 {
                let d = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                match cds.dwData {
                    1 => {
                        let ok = slots::handle_notify(d) as isize;
                        let _ = forward(h, m, w, l); // mirror to Explorer so Workspace 1 taskbar keeps its tray icons
                        return LRESULT(ok);
                    }
                    3 => {
                        if !super::taskbar::hiding() {
                            if let Some(r) = forward(h, m, w, l) { return LRESULT(r); }
                        }
                        return LRESULT(handle_rect_query(d));
                    }
                    _ => return LRESULT(forward(h, m, w, l).unwrap_or(0)),
                }
            }
            return LRESULT(forward(h, m, w, l).unwrap_or(0));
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
