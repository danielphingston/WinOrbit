//! The zoom as it is seen: a picture of the screen as it was moves and fades, while the windows change size once, below. Live
//! previews would not do: they lack the blur behind windows, and show programs that have not drawn themselves yet.
//! A thread of its own draws, so that keys are taken in the meantime. It has windows only while something flies.
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use orbit_wm::core::flight::Flight;
use orbit_wm::core::geom::Rect;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;

const CLASS: &str = "OrbitWmFlight";
const PICTURE: &str = "OrbitWmPicture";

struct Job {
    flight: Flight,
    time: Duration,
    /// Told once the picture is on the screen, so that nothing shows of what happens below.
    seen: Sender<()>,
}

pub struct Flights(Sender<Job>);

/// Whether the user wants things to move, in the settings of Windows.
fn wanted() -> bool {
    let mut on: i32 = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as _, 0) };
    on != 0
}

impl Flights {
    pub fn new() -> Self {
        let (to, jobs) = channel();
        std::thread::spawn(move || run(&jobs));
        Self(to)
    }

    /// To be called before anything moves.
    pub fn start(&self, flight: Flight, ms: i32) {
        if ms <= 0 || !wanted() {
            return;
        }
        let (seen, answer) = channel();
        if self.0.send(Job { flight, time: Duration::from_millis(ms as u64), seen }).is_ok() {
            // Windows may be busy: then the zoom comes first
            _ = answer.recv_timeout(Duration::from_millis(150));
        }
    }
}

fn window(class: &str, ex: u32, r: Rect) -> HWND {
    unsafe {
        let w = CreateWindowExW(ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wide(class).as_ptr(), null(), WS_POPUP, r.x, r.y, r.w, r.h, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        let on = 1i32;
        DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &on as *const i32 as _, 4);
        w
    }
}

/// Part of the screen as it was. It is on a hidden window of its own, so that Windows does the scaling, on the graphics card.
struct Picture {
    window: HWND,
    size: (i32, i32),
    preview: isize,
}

impl Picture {
    fn take(r: Rect, stage: HWND) -> Self {
        unsafe {
            let w = window(PICTURE, 0, r);
            let on = 1i32;
            DwmSetWindowAttribute(w, DWMWA_CLOAK as u32, &on as *const i32 as _, 4);
            let round = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(w, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const i32 as _, 4);
            ShowWindow(w, SW_SHOWNOACTIVATE);
            let (screen, to) = (GetDC(null_mut()), GetDC(w));
            BitBlt(to, 0, 0, r.w, r.h, screen, r.x, r.y, SRCCOPY);
            ReleaseDC(w, to);
            ReleaseDC(null_mut(), screen);
            GdiFlush();
            let mut preview = 0;
            DwmRegisterThumbnail(stage, w, &mut preview);
            Self { window: w, size: (r.w, r.h), preview }
        }
    }

    /// Puts it at `r` on a stage of that size. Only the part that is seen there is given to Windows, which draws a picture that
    /// goes beyond the stage in the wrong place.
    fn show(&self, r: Rect, stage: (i32, i32), alpha: u8) {
        let part = |at: i32, long: i32, stage: i32, own: i32| {
            let (a, b) = (at.max(0), (at + long).min(stage));
            let of = |v: i32| ((v - at) as f64 * own as f64 / long as f64).round() as i32;
            (a, b, of(a), of(b))
        };
        let (left, right, l, r2) = part(r.x, r.w, stage.0, self.size.0);
        let (top, bottom, t, b) = part(r.y, r.h, stage.1, self.size.1);
        let mut p: DWM_THUMBNAIL_PROPERTIES = unsafe { zeroed() };
        p.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE;
        p.rcDestination = RECT { left, top, right, bottom };
        p.rcSource = RECT { left: l, top: t, right: r2, bottom: b };
        (p.opacity, p.fVisible) = (alpha, 1);
        unsafe { DwmUpdateThumbnailProperties(self.preview, &p) };
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            DwmUnregisterThumbnail(self.preview);
            DestroyWindow(self.window);
        }
    }
}

/// What the picture moves over. There is nothing on it but the picture, so that the windows below are seen around it.
struct Stage(HWND, Rect);

impl Stage {
    fn new(area: Rect) -> Self {
        Self(window(CLASS, WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP, area), area)
    }

    fn show(&self, f: &Flight, picture: &Picture, t: f64) {
        let (r, alpha) = f.at(t);
        picture.show(Rect::new(r.x - self.1.x, r.y - self.1.y, r.w, r.h), (self.1.w, self.1.h), alpha);
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

fn run(jobs: &Receiver<Job>) {
    for name in [CLASS, PICTURE] {
        let name = wide(name);
        unsafe { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: GetModuleHandleW(null()), lpszClassName: name.as_ptr(), ..zeroed() }) };
    }
    while let Ok(job) = jobs.recv() {
        let mut next = Some(job);
        // both, with the time it began
        let mut now: Option<(Job, Stage, Picture, Instant)> = None;
        loop {
            if let Some(job) = next.take().or_else(|| jobs.try_recv().ok()) {
                let stage = Stage::new(job.flight.area);
                // if one is on its way, its present state is in the picture
                let picture = Picture::take(job.flight.from, stage.0);
                stage.show(&job.flight, &picture, 0.0);
                unsafe {
                    ShowWindow(stage.0, SW_SHOWNOACTIVATE);
                    DwmFlush();
                    DwmFlush();
                }
                _ = job.seen.send(());
                now = Some((job, stage, picture, Instant::now())); // the old one goes only now
            }
            let Some((job, stage, picture, begun)) = &now else { break };
            let t = begun.elapsed().as_secs_f64() / job.time.as_secs_f64();
            stage.show(&job.flight, picture, t);
            unsafe {
                let mut m: MSG = zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&m);
                }
                DwmFlush(); // the next picture of the screen
            }
            if t >= 1.0 {
                break;
            }
        }
    }
}
