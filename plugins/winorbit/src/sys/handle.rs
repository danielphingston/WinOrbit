//! The bar at the bottom of the screen that a finger pulls up to get home, as there may be no Windows key. Pushed to a
//! side it leads to the program used before.
//!
//! It only exists on computers with a touch screen, on a thread of its own, and shows itself once a finger has
//! touched the screen. A mouse that comes near makes it go away until the next touch, so it is never in its way.
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use orbit_core::{smooth, R, V2};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::hook::{WM_ALTTAB, WM_ALTTAB_END, WM_OVERVIEW, WM_TOGGLE};
use super::windows::{full_screen_in_front, monitor_at};
use super::touch;

const CLASS: PCWSTR = w!("WinOrbitHandle");
/// The area a finger can take, in logical pixels.
const AREA: (f64, f64) = (280.0, 36.0);
/// How far up it has to be pulled.
const REACH: f64 = 32.0;
/// How far to a side it has to be pushed for the program used before.
const ASIDE: f64 = 44.0;
/// Resting this long after pulling it up asks for the windows instead of home.
const REST: f64 = 0.28;
/// Timers: whether to be there at all, and whether the finger rests.
const LOOK: usize = 1;
const RESTING: usize = 2;

static ON: AtomicBool = AtomicBool::new(false);
static MAP: AtomicIsize = AtomicIsize::new(0);
static MAP_SHOWN: OnceLock<Arc<AtomicBool>> = OnceLock::new();

#[derive(Default)]
struct Bar {
    shown: bool,
    /// Where it is drawn, to draw it again only when that changes.
    at: R,
    scale: f64,
    /// The finger on it: its number, where it came down and is, and since when it is there.
    finger: Option<(u32, V2, V2, Instant)>,
    /// When a finger last touched the screen anywhere.
    touched: Option<Instant>,
    /// Where the mouse came in, and whether it has made the bar go away.
    mouse: Option<V2>,
    dodged: bool,
}

thread_local! {
    static BAR: RefCell<Bar> = RefCell::default();
}

#[derive(Debug, PartialEq)]
enum Way {
    Nowhere,
    Home,
    Windows,
    Previous,
}

/// Where a finger leads that went `right` and `up` in logical pixels and has rested for some seconds.
fn way(right: f64, up: f64, rest: f64) -> Way {
    match up {
        _ if up >= REACH && rest >= REST => Way::Windows,
        _ if up >= REACH => Way::Home,
        _ if right.abs() >= ASIDE => Way::Previous,
        // A tap. It is a button as well, for those who do not know the gesture.
        _ if up.abs() < 12.0 && right.abs() < 12.0 => Way::Home,
        _ => Way::Nowhere,
    }
}

/// The setting.
pub fn set(on: bool) {
    ON.store(on, Relaxed);
}

pub fn spawn(map: HWND, shown: Arc<AtomicBool>, on: bool) {
    set(on);
    if !touch::has_screen() || MAP_SHOWN.set(shown).is_err() {
        return;
    }
    MAP.store(map.0 as isize, Relaxed);
    let run = || unsafe {
        if let Err(e) = create() {
            return crate::store::log(&format!("home bar: {e}"));
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    };
    let _ = std::thread::Builder::new().name("home-bar".into()).spawn(run);
}

unsafe fn create() -> windows::core::Result<()> {
    let inst = GetModuleHandleW(None)?.into();
    let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
    RegisterClassW(&class);
    let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let h = CreateWindowExW(ex, CLASS, w!("WinOrbit home"), WS_POPUP, 0, 0, 1, 1, None, None, inst, None)?;
    touch::quiet(h);
    // Touch screens tell us about every contact, also those in other programs. Nothing comes while nobody touches it.
    let screen = RAWINPUTDEVICE { usUsagePage: 0x0D, usUsage: 0x04, dwFlags: RIDEV_INPUTSINK, hwndTarget: h };
    RegisterRawInputDevices(&[screen], size_of::<RAWINPUTDEVICE>() as u32)
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let screen = || V2 { x: (l.0 & 0xFFFF) as i16 as f64, y: (l.0 >> 16 & 0xFFFF) as i16 as f64 };
    match m {
        WM_INPUT => touched(h),
        WM_TIMER if w.0 == LOOK => look(h),
        WM_TIMER if w.0 == RESTING => rested(h),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => look(h),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_POINTERACTIVATE => return LRESULT(touch::PA_NOACTIVATE),
        WM_MOUSEMOVE => dodge(h, screen()),
        WM_POINTERDOWN if touch::is_finger(w) => {
            let now = Instant::now();
            BAR.with_borrow_mut(|b| b.finger = Some((touch::id(w), screen(), screen(), now)));
            SetTimer(h, RESTING, 60, None);
            return LRESULT(0);
        }
        WM_POINTERUPDATE if touch::is_finger(w) => {
            BAR.with_borrow_mut(|b| {
                let steady = 4.0 * b.scale;
                if let Some(f) = b.finger.as_mut().filter(|f| f.0 == touch::id(w) && f.2.dist(screen()) > steady) {
                    (f.2, f.3) = (screen(), Instant::now());
                }
            });
            return LRESULT(0);
        }
        WM_POINTERUP if touch::is_finger(w) => {
            let _ = KillTimer(h, RESTING);
            let done = BAR.with_borrow_mut(|b| Some((b.finger.take_if(|f| f.0 == touch::id(w))?, b.scale)));
            if let Some(((_, from, at, since), s)) = done.filter(|_| !touch::cancelled(w)) {
                lead(way((at.x - from.x) / s, (from.y - at.y) / s, since.elapsed().as_secs_f64()));
            }
            return LRESULT(0);
        }
        WM_POINTERCAPTURECHANGED => BAR.with_borrow_mut(|b| b.finger = None),
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

fn lead(to: Way) {
    let post = |msg, w| unsafe { _ = PostMessageW(HWND(MAP.load(Relaxed) as _), msg, WPARAM(w), LPARAM(0)) };
    match to {
        Way::Nowhere => {}
        Way::Home => post(WM_TOGGLE, 0),
        Way::Windows => post(WM_OVERVIEW, 0),
        // The same as a short Alt+Tab.
        Way::Previous => {
            post(WM_ALTTAB, 1);
            post(WM_ALTTAB_END, 1);
        }
    }
}

/// The finger is still there. Once it rests high enough the windows come without waiting for it to lift.
fn rested(h: HWND) {
    let windows = BAR.with_borrow_mut(|b| {
        let s = b.scale;
        let up = |f: &mut (u32, V2, V2, Instant)| way((f.2.x - f.1.x) / s, (f.1.y - f.2.y) / s, f.3.elapsed().as_secs_f64()) == Way::Windows;
        b.finger.take_if(up).is_some()
    });
    if windows {
        unsafe {
            let _ = KillTimer(h, RESTING);
        }
        lead(Way::Windows);
    }
}

/// A finger touches the screen, here or in any other program. This comes over a hundred times a second.
fn touched(h: HWND) {
    let again = BAR.with_borrow_mut(|b| {
        b.dodged = false;
        b.mouse = None;
        let recent = b.touched.is_some_and(|t| t.elapsed() < Duration::from_millis(400));
        if !recent {
            b.touched = Some(Instant::now());
        }
        !recent
    });
    if again {
        unsafe { SetCoalescableTimer(h, LOOK, 1000, None, 500) };
        look(h);
    }
}

/// The mouse is over the bar. Windows also reports one that only rests where the bar appears.
fn dodge(h: HWND, p: V2) {
    let away = BAR.with_borrow_mut(|b| {
        let from = *b.mouse.get_or_insert(p);
        b.dodged |= from.dist(p) > 3.0;
        b.dodged
    });
    if away {
        look(h);
    }
}

/// Shows or hides the bar, whichever is due.
fn look(h: HWND) {
    let (dodged, busy, stale) = BAR.with_borrow(|b| (b.dodged, b.finger.is_some(), b.touched.is_none_or(|t| t.elapsed() > Duration::from_secs(5))));
    if busy {
        return;
    }
    let map = MAP_SHOWN.get().is_some_and(|s| s.load(Relaxed));
    let on = ON.load(Relaxed) && !dodged && !map && !BAR.with_borrow(|b| b.touched.is_none()) && !full_screen_in_front();
    unsafe {
        if on {
            place(h);
        } else {
            let _ = ShowWindow(h, SW_HIDE);
            if stale {
                let _ = KillTimer(h, LOOK); // the next touch starts it again
            }
        }
    }
    BAR.with_borrow_mut(|b| b.shown = on);
}

/// At the bottom of the screen that can be touched, above the taskbar.
unsafe fn place(h: HWND) {
    let mon = touch::monitor().unwrap_or_else(|| MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY));
    let work = monitor_at(mon).1;
    let (mut dpi, mut same) = (96, 96);
    let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    let s = dpi as f64 / 96.0;
    let (w, d) = ((AREA.0 * s).round(), (AREA.1 * s).round());
    let r = R::new((work.center().x - w / 2.0).round(), work.bottom() - d, w, d);
    let (moved, shown) = BAR.with_borrow_mut(|b| {
        let moved = b.at != r || b.scale != s;
        (b.at, b.scale) = (r, s);
        (moved, b.shown)
    });
    if moved {
        draw(h, r, s);
    }
    if !shown || moved {
        let _ = SetWindowPos(h, HWND_TOPMOST, r.x as i32, r.y as i32, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

unsafe fn draw(h: HWND, r: R, s: f64) {
    let (w, d) = (r.w as i32, r.h as i32);
    let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -d, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let info = BITMAPINFO { bmiHeader: head, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let dc = CreateCompatibleDC(None);
    if let Ok(bmp) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * d) as usize);
        for (i, p) in px.iter_mut().enumerate() {
            *p = colour(V2 { x: (i as i32 % w) as f64 + 0.5, y: (i as i32 / w) as f64 + 0.5 }, r.w, r.h, s);
        }
        let old = SelectObject(dc, bmp);
        let (at, size, from) = (POINT { x: r.x as i32, y: r.y as i32 }, windows::Win32::Foundation::SIZE { cx: w, cy: d }, POINT::default());
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let _ = UpdateLayeredWindow(h, None, Some(&at), Some(&size), dc, Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp);
    }
    let _ = DeleteDC(dc);
}

/// White with a dark rim, to be seen on anything. The rest is all but invisible: fully so, fingers would go through it.
fn colour(p: V2, w: f64, h: f64, s: f64) -> u32 {
    let half = 70.0 * s;
    let near = V2 { x: p.x.clamp(w / 2.0 - half, w / 2.0 + half), y: h / 2.0 };
    let d = p.dist(near) / s;
    let ink = 1.0 - smooth(2.2, 3.0, d);
    let rim = 1.0 - smooth(3.0, 4.6, d);
    let alpha = (0.88 * ink + 0.38 * rim * (1.0 - ink)).max(1.0 / 255.0);
    let white = (0.88 * ink * 255.0).round() as u32;
    (((alpha * 255.0).round() as u32) << 24) | (white * 0x0001_0101)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulling_up_leads_home_and_resting_to_the_windows() {
        assert_eq!((way(0.0, 80.0, 0.05), way(10.0, 80.0, 0.5), way(2.0, 1.0, 0.1)), (Way::Home, Way::Windows, Way::Home));
        assert_eq!((way(90.0, 5.0, 0.1), way(-90.0, -3.0, 0.1), way(90.0, 60.0, 0.1)), (Way::Previous, Way::Previous, Way::Home));
        // Too short to be meant.
        assert_eq!((way(30.0, 3.0, 0.1), way(0.0, 22.0, 1.0)), (Way::Nowhere, Way::Nowhere));
    }

    #[test]
    fn all_of_the_bar_catches_fingers_and_only_its_middle_is_seen() {
        for s in [1.0, 2.0] {
            let (w, h) = (AREA.0 * s, AREA.1 * s);
            let alpha = |x: f64, y: f64| colour(V2 { x, y }, w, h, s) >> 24;
            assert!(alpha(w / 2.0, h / 2.0) > 200);
            assert_eq!((alpha(0.5, 0.5), alpha(w - 0.5, h - 0.5)), (1, 1));
            // Colours are multiplied with the opacity, so none may exceed it.
            assert!((0..w as i32).all(|x| { let c = colour(V2 { x: x as f64, y: h / 2.0 }, w, h, s); c & 0xFF <= c >> 24 }));
        }
    }
}
