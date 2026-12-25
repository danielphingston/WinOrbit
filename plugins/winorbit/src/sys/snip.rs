//! A screenshot tool that needs neither Explorer nor ShellAppRuntime, unlike Snipping Tool.
//!
//! Runs as a process of its own (`--snip`), so it can cover everything including the map.
//! Drag a region, or press Enter for the whole screen. The picture goes to
//! the clipboard and to Pictures\Screenshots.
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use orbit_core::{R, V2};
use windows::core::{w, Error, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::gfx::Pixels;
use super::shell::{open, pictures, save_png};
use super::windows::monitor_at;

const CLASS: PCWSTR = w!("WinOrbitSnip");

/// A memory bitmap that can be drawn from and to.
struct Canvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl Canvas {
    unsafe fn new(like: HDC, w: i32, h: i32) -> Self {
        let dc = CreateCompatibleDC(like);
        let bmp = CreateCompatibleBitmap(like, w, h);
        let old = SelectObject(dc, bmp);
        Self { dc, bmp, old }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp);
            let _ = DeleteDC(self.dc);
        }
    }
}

struct Snip {
    /// Every monitor together, in virtual-screen pixels. Everything else is relative to it.
    all: R,
    shot: Canvas,
    dim: Canvas,
    back: Canvas,
    mouse: V2,
    from: Option<V2>,
    done: Option<R>,
    /// Shown for a moment afterwards: the picture's size and file.
    saved: Option<(R, PathBuf)>,
    clicked: bool,
}

thread_local! {
    static SNIP: RefCell<Option<Snip>> = const { RefCell::new(None) };
}

fn between(a: V2, b: V2) -> R {
    R::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
}

fn clip(r: R, to: R) -> R {
    let (x, y) = (r.x.max(to.x), r.y.max(to.y));
    R::new(x, y, (r.right().min(to.right()) - x).max(0.0), (r.bottom().min(to.bottom()) - y).max(0.0))
}

impl Snip {
    fn dragged(&self) -> Option<R> {
        let r = clip(between(self.from?, self.mouse), R::new(0.0, 0.0, self.all.w, self.all.h));
        (r.w > 4.0 && r.h > 4.0).then_some(r)
    }


    unsafe fn paint(&self, to: HDC) {
        let (w, h) = (self.all.w as i32, self.all.h as i32);
        let dc = self.back.dc;
        let _ = BitBlt(dc, 0, 0, w, h, self.dim.dc, 0, 0, SRCCOPY);
        if let Some(r) = self.dragged() {
            let (x, y, rw, rh) = (r.x as i32, r.y as i32, r.w as i32, r.h as i32);
            let _ = BitBlt(dc, x, y, rw, rh, self.shot.dc, x, y, SRCCOPY);
            let brush = CreateSolidBrush(COLORREF(0x0038_9BF7));
            FrameRect(dc, &RECT { left: x - 1, top: y - 1, right: x + rw + 1, bottom: y + rh + 1 }, brush);
            let _ = DeleteObject(brush);
            text(dc, &format!(" {rw} × {rh} "), x + 2, if y > 34 { y - 30 } else { y + 8 });
        } else {
            let at = self.mouse;
            text(dc, " Drag a region. Enter takes everything, Esc cancels ", at.x as i32 + 18, at.y as i32 + 22);
        }
        let _ = BitBlt(to, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    }
}

unsafe fn text(dc: HDC, s: &str, x: i32, y: i32) {
    let font = CreateFontW(-15, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));
    let old = SelectObject(dc, font);
    SetTextColor(dc, COLORREF(0x00FF_FFFF));
    SetBkColor(dc, COLORREF(0x0022_1A16));
    let t: Vec<u16> = s.encode_utf16().collect();
    let _ = TextOutW(dc, x, y, &t);
    SelectObject(dc, old);
    let _ = DeleteObject(font);
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let at = V2 { x: (l.0 & 0xFFFF) as i16 as f64, y: (l.0 >> 16 & 0xFFFF) as i16 as f64 };
    let with = |f: &mut dyn FnMut(&mut Snip)| {
        SNIP.with_borrow_mut(|s| {
            if let Some(s) = s {
                f(s)
            }
        })
    };
    match m {
        WM_ERASEBKGND => return LRESULT(1),
        WM_SETCURSOR => {
            let mut shape = IDC_CROSS;
            with(&mut |s| {
                if s.done.is_some() || s.saved.is_some() {
                    shape = IDC_ARROW;
                }
            });
            SetCursor(LoadCursorW(None, shape).unwrap_or_default());
            return LRESULT(1);
        }
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            with(&mut |s| match &s.saved {
                None => s.paint(dc),
                Some((r, path)) => {
                    let mut c = RECT::default();
                    let _ = GetClientRect(h, &mut c);
                    let bg = CreateSolidBrush(COLORREF(0x0022_1A16));
                    FillRect(dc, &c, bg);
                    let _ = DeleteObject(bg);
                    let fit = R::new(8.0, 8.0, 120.0, c.bottom as f64 - 16.0).fit(r.w / r.h.max(1.0));
                    SetStretchBltMode(dc, HALFTONE);
                    let (sx, sy, sw, sh) = (r.x as i32, r.y as i32, r.w as i32, r.h as i32);
                    let _ = StretchBlt(dc, fit.x as i32, fit.y as i32, fit.w as i32, fit.h as i32, s.shot.dc, sx, sy, sw, sh, SRCCOPY);
                    text(dc, "Copied and saved", 142, 18);
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    text(dc, &name, 142, 42);
                    text(dc, "Click to open", 142, 66);
                }
            });
            let _ = EndPaint(h, &p);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            with(&mut |s| s.mouse = at);
            let _ = InvalidateRect(h, None, false);
        }
        WM_LBUTTONDOWN => {
            SetCapture(h);
            with(&mut |s| (s.mouse, s.from) = (at, Some(at)));
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let mut finished = false;
            with(&mut |s| {
                s.mouse = at;
                s.clicked = s.saved.is_some();
                s.done = s.dragged();
                finished = s.clicked || s.done.is_some();
                s.from = None;
            });
            // A plain click takes nothing and the user can go on to drag.
            if finished {
                PostQuitMessage(0);
            }
            let _ = InvalidateRect(h, None, false);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_RETURN.0 => {
            with(&mut |s| s.done = Some(R::new(0.0, 0.0, s.all.w, s.all.h)));
            PostQuitMessage(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => PostQuitMessage(0),
        WM_RBUTTONUP | WM_TIMER | WM_CLOSE => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, wp, l),
    }
    LRESULT(0)
}

unsafe fn pump() {
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}

/// `whole` takes the entire screen without asking. `delay` lets the map get out of the way.
pub fn run(delay: Duration, whole: bool) -> std::result::Result<(), String> {
    std::thread::sleep(delay);
    unsafe { take(whole) }.map_err(|e| format!("screenshot: {}", e.message()))
}

unsafe fn take(whole: bool) -> Result<()> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let m = |i| GetSystemMetrics(i);
    let (x, y, w, h) = (m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN));
    let all = R::new(x as f64, y as f64, w as f64, h as f64);
    // An earlier picture's confirmation must not end up in this one.
    for _ in 0..20 {
        let Ok(old) = FindWindowW(CLASS, None) else { break };
        let _ = PostMessageW(old, WM_CLOSE, WPARAM(0), LPARAM(0));
        std::thread::sleep(Duration::from_millis(25));
    }

    let screen = GetDC(None);
    let [shot, dim, back] = [(); 3].map(|_| Canvas::new(screen, w, h));
    BitBlt(shot.dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT)?;
    // Black at half strength over the picture.
    let half = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 140, ..Default::default() };
    let _ = GdiAlphaBlend(dim.dc, 0, 0, w, h, shot.dc, 0, 0, w, h, half);
    ReleaseDC(None, screen);

    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let mouse = V2 { x: p.x as f64 - all.x, y: p.y as f64 - all.y };
    let full = R::new(0.0, 0.0, all.w, all.h);
    SNIP.set(Some(Snip { all, shot, dim, back, mouse, from: None, done: whole.then_some(full), saved: None, clicked: false }));

    let inst = GetModuleHandleW(None)?;
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: inst.into(),
        lpszClassName: CLASS,
        ..Default::default()
    });
    let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, CLASS, w!("Screenshot"), WS_POPUP, x, y, w, h, None, None, inst, None)?;
    if !whole {
        let _ = ShowWindow(win, SW_SHOW);
        super::hook::nudge();
        let _ = SetForegroundWindow(win);
        pump();
        // Windows keeps the last pointer until the mouse moves over another window.
        SetCursor(LoadCursorW(None, IDC_ARROW)?);
    }
    let area = SNIP.with_borrow(|s| s.as_ref().and_then(|s| s.done)).filter(|r| r.w >= 1.0 && r.h >= 1.0);
    let Some(r) = area else { return Ok(()) };
    let _ = ShowWindow(win, SW_HIDE);

    let path = file_name();
    let (cw, ch) = (r.w as i32, r.h as i32);
    SNIP.with_borrow(|s| -> Result<()> {
        let s = s.as_ref().expect("set above");
        let cut = Canvas::new(s.shot.dc, cw, ch);
        BitBlt(cut.dc, 0, 0, cw, ch, s.shot.dc, r.x as i32, r.y as i32, SRCCOPY)?;
        let pixels = read(&cut, cw, ch);
        copy(win, &pixels)?;
        save_png(&pixels, &path)
    })?;

    // A small confirmation above the bottom right corner.
    let (_, work) = monitor_at(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST));
    let (bw, bh) = (430, 100);
    let (bx, by) = (work.right() as i32 - bw - 20, work.bottom() as i32 - bh - 20);
    SNIP.with_borrow_mut(|s| {
        if let Some(s) = s {
            (s.saved, s.done) = (Some((r, path.clone())), None);
        }
    });
    let _ = SetWindowPos(win, HWND_TOPMOST, bx, by, bw, bh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    let _ = InvalidateRect(win, None, false);
    SetTimer(win, 1, 3500, None);
    pump();
    if SNIP.with_borrow(|s| s.as_ref().is_some_and(|s| s.clicked)) {
        let _ = open(&path.to_string_lossy(), &[]);
    }
    Ok(())
}

fn file_name() -> PathBuf {
    let dir = pictures().join("Screenshots");
    let _ = std::fs::create_dir_all(&dir);
    let t = unsafe { GetLocalTime() };
    dir.join(format!(
        "Screenshot {}-{:02}-{:02} {:02}{:02}{:02}.png",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    ))
}

unsafe fn read(c: &Canvas, w: i32, h: i32) -> Pixels {
    let mut info = BITMAPINFO { bmiHeader: header(w, -h), ..Default::default() };
    let mut data = vec![0u8; (w * h * 4) as usize];
    // The bitmap must not be selected while it is read.
    SelectObject(c.dc, c.old);
    GetDIBits(c.dc, c.bmp, 0, h as u32, Some(data.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
    SelectObject(c.dc, c.bmp);
    data.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    Pixels { w: w as u32, h: h as u32, data }
}

/// Negative height means the first row is the top one.
fn header(w: i32, h: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: h,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    }
}

/// The picture as a device-independent bitmap: a header, then the rows from bottom to top.
fn dib(p: &Pixels) -> Vec<u8> {
    let head = header(p.w as i32, p.h as i32);
    let head = unsafe { std::slice::from_raw_parts(&head as *const _ as *const u8, size_of_val(&head)) };
    let rows = p.data.chunks_exact(p.w as usize * 4).rev().flatten();
    head.iter().chain(rows).copied().collect()
}

/// Puts the picture on the clipboard in the form every program reads.
unsafe fn copy(owner: HWND, p: &Pixels) -> Result<()> {
    use windows::Win32::System::Memory::*;
    let bytes = dib(p);
    let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
    let to = GlobalLock(mem) as *mut u8;
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
    let _ = GlobalUnlock(mem);
    // Another program may be holding the clipboard for a moment.
    for _ in 0..10 {
        if OpenClipboard(owner).is_ok() {
            let _ = EmptyClipboard();
            const CF_DIB: u32 = 8;
            let r = SetClipboardData(CF_DIB, HANDLE(mem.0));
            let _ = CloseClipboard();
            return r.map(|_| ());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Err(Error::from_win32())
}

/// Starts the tool in its own process.
pub fn launch(delay_ms: u32, whole: bool) -> std::result::Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    let mut c = std::process::Command::new(exe);
    c.arg("--snip").arg(delay_ms.to_string());
    if whole {
        c.arg("--whole");
    }
    c.spawn().map(|_| ()).map_err(|e| format!("Could not take a screenshot: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_captured_part_keeps_its_pixels_and_row_order() {
        unsafe {
            let screen = GetDC(None);
            let (from, cut) = (Canvas::new(screen, 40, 30), Canvas::new(screen, 3, 2));
            ReleaseDC(None, screen);
            // One red pixel, which becomes the last of the first row.
            SetPixel(from.dc, 12, 10, COLORREF(0x0000_00FF));
            BitBlt(cut.dc, 0, 0, 3, 2, from.dc, 10, 10, SRCCOPY).unwrap();
            let p = read(&cut, 3, 2);
            assert_eq!((p.w, p.h, p.data.len()), (3, 2, 24));
            assert_eq!(p.data[8..12], [0, 0, 255, 255]);
            assert_eq!(p.data[20..24], [0, 0, 0, 255]);
            let d = dib(&p);
            assert_eq!((d.len(), d[0]), (40 + 24, 40));
            assert_eq!(d[40 + 12 + 8..], [0, 0, 255, 255]);
        }
    }

    #[test]
    fn regions_work_in_any_direction_and_stay_on_screen() {
        let r = between(V2 { x: 50.0, y: 80.0 }, V2 { x: 10.0, y: 20.0 });
        assert_eq!(r, R::new(10.0, 20.0, 40.0, 60.0));
        let screen = R::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(clip(R::new(-8.0, -8.0, 116.0, 116.0), screen), screen);
        assert_eq!(clip(R::new(200.0, 0.0, 10.0, 10.0), screen).w, 0.0);
    }
}
