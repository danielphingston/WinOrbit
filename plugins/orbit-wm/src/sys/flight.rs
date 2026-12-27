//! The zoom as it is seen: live previews of the windows fly over the screen, while the windows themselves change size once,
//! below. A thread of its own draws, so that keys are taken in the meantime. It has a window only while something flies.
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use orbit_wm::core::flight::Flyer;
use orbit_wm::core::geom::Rect;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::wide;
use super::windows::h;

const CLASS: &str = "OrbitWmFlight";
/// Sent to our main window: everything has landed.
pub const WM_LANDED: u32 = WM_APP + 4;

enum Job {
    /// Over this part of the screen. Answers once the first picture is seen, so that nothing shows of what happens below.
    Start { area: Rect, flyers: Vec<Flyer>, time: Duration, seen: Sender<()> },
    /// Those that were not there yet at the start.
    More(Vec<Flyer>),
}

pub struct Flights {
    to: Sender<Job>,
    /// Until `WM_LANDED`.
    pub on: bool,
}

/// Whether the user wants things to move, in the settings of Windows.
fn wanted() -> bool {
    let mut on: i32 = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as _, 0) };
    on != 0
}

impl Flights {
    pub fn new(main: HWND) -> Self {
        let (to, jobs) = channel();
        let main = main as isize;
        std::thread::spawn(move || run(&jobs, main));
        Self { to, on: false }
    }

    /// False if nothing flies.
    pub fn start(&mut self, area: Rect, flyers: Vec<Flyer>, ms: i32) -> bool {
        if ms <= 0 || !wanted() {
            return false;
        }
        let (seen, answer) = channel();
        self.on = self.to.send(Job::Start { area, flyers, time: Duration::from_millis(ms as u64), seen }).is_ok();
        // Windows may be busy: then the zoom comes first
        self.on && answer.recv_timeout(Duration::from_millis(100)).is_ok()
    }

    pub fn more(&self, flyers: Vec<Flyer>) {
        if self.on && !flyers.is_empty() {
            _ = self.to.send(Job::More(flyers));
        }
    }
}

/// A live preview on the stage.
struct Preview(isize);

impl Preview {
    fn new(stage: HWND, of: HWND) -> Option<Self> {
        let mut id = 0;
        (unsafe { DwmRegisterThumbnail(stage, of, &mut id) } == S_OK).then_some(Self(id))
    }

    /// `part` of what it is a preview of; None: all of it.
    fn show(&self, at: Rect, alpha: u8, part: Option<Rect>) {
        let rect = |r: Rect| RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
        let mut p: DWM_THUMBNAIL_PROPERTIES = unsafe { zeroed() };
        p.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE;
        (p.rcDestination, p.opacity, p.fVisible) = (rect(at), alpha, 1);
        if let Some(r) = part {
            p.dwFlags |= DWM_TNP_RECTSOURCE;
            p.rcSource = rect(r);
        }
        unsafe { DwmUpdateThumbnailProperties(self.0, &p) };
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        unsafe { DwmUnregisterThumbnail(self.0) };
    }
}

struct Stage {
    window: HWND,
    area: Rect,
    desk: Option<Preview>,
    flyers: Vec<(Flyer, Option<Preview>)>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.flyers.clear();
        self.desk = None;
        unsafe { DestroyWindow(self.window) };
    }
}

impl Stage {
    fn new(area: Rect) -> Self {
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let window = unsafe {
            let w = CreateWindowExW(ex, wide(CLASS).as_ptr(), null(), WS_POPUP, area.x, area.y, area.w, area.h, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            SetLayeredWindowAttributes(w, 0, 255, LWA_ALPHA);
            let on = 1i32;
            DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &on as *const i32 as _, 4);
            w
        };
        Self { window, area, desk: None, flyers: vec![] }
    }

    /// Later previews lie over earlier ones, so all are made anew.
    fn cast(&mut self, mut flyers: Vec<Flyer>) {
        flyers.sort_by_key(|f| f.layer);
        let shell = unsafe { GetShellWindow() };
        let desk = Preview::new(self.window, shell);
        if let Some(d) = &desk {
            let mut all: RECT = unsafe { zeroed() };
            unsafe { GetWindowRect(shell, &mut all) };
            let a = self.area;
            d.show(Rect::new(0, 0, a.w, a.h), 255, Some(Rect::new(a.x - all.left, a.y - all.top, a.w, a.h)));
        }
        let new = flyers.into_iter().map(|f| (f, Preview::new(self.window, h(f.win)))).collect();
        // the old ones go only now, or the stage would be empty for a moment
        (self.desk, self.flyers) = (desk, new);
    }

    fn show(&self, t: f64) {
        for (f, preview) in &self.flyers {
            let (r, alpha) = f.at(t);
            if let Some(p) = preview {
                p.show(Rect::new(r.x - self.area.x, r.y - self.area.y, r.w, r.h), alpha, None);
            }
        }
    }
}

fn run(jobs: &Receiver<Job>, main: isize) {
    unsafe {
        let name = wide(CLASS);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: GetModuleHandleW(null()), lpszClassName: name.as_ptr(), ..zeroed() });
    }
    while let Ok(job) = jobs.recv() {
        let mut next = Some(job);
        let mut stage: Option<Stage> = None;
        let (mut begun, mut time) = (Instant::now(), Duration::ZERO);
        loop {
            let t = if time.is_zero() { 1.0 } else { begun.elapsed().as_secs_f64() / time.as_secs_f64() };
            let mut answer = None;
            match next.take().or_else(|| jobs.try_recv().ok()) {
                Some(Job::Start { area, mut flyers, time: long, seen }) => {
                    let mut s = stage.take().filter(|s| s.area == area).unwrap_or_else(|| Stage::new(area));
                    // zoomed again on the way: on from where they are
                    for f in &mut flyers {
                        if let Some((old, _)) = s.flyers.iter().find(|o| o.0.win == f.win) {
                            f.from = old.at(t).0;
                        }
                    }
                    s.cast(flyers);
                    (begun, time, answer) = (Instant::now(), long, Some(seen));
                    stage = Some(s);
                }
                Some(Job::More(new)) => {
                    if let Some(s) = &mut stage {
                        let old: Vec<Flyer> = s.flyers.iter().map(|f| f.0).filter(|f| !new.iter().any(|n| n.win == f.win)).collect();
                        s.cast(old.into_iter().chain(new).collect());
                    }
                }
                None if t >= 1.0 => break,
                None => {}
            }
            let Some(s) = &stage else { break };
            s.show(if answer.is_some() { 0.0 } else { begun.elapsed().as_secs_f64() / time.as_secs_f64() });
            unsafe {
                if answer.is_some() {
                    ShowWindow(s.window, SW_SHOWNOACTIVATE);
                }
                let mut m: MSG = zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&m);
                }
                DwmFlush(); // the next picture of the screen
            }
            if let Some(a) = answer {
                unsafe { DwmFlush() };
                _ = a.send(());
                begun = Instant::now();
            }
        }
        unsafe { PostMessageW(main as HWND, WM_LANDED, 0, 0) };
        // what was below comes into view with borders and icons in place
        unsafe { DwmFlush() };
        drop(stage);
    }
}
