//! The zoom as it is seen: pictures of the tiles as they were move over the windows, which change size once, below, and then fade.
//! Live previews would not do: they lack the blur behind windows, and show programs that have not drawn themselves yet.
//! A thread of its own draws, so that keys are taken in the meantime. It has windows only while something flies.
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use orbit_wm::core::flight::Flight;
use orbit_wm::core::geom::Rect;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::picture::{self, Cut, Layer, Picture, window};
use super::wide;

const CLASS: &str = "OrbitWmFlight";
/// How long windows may take to go where they belong, when a zoom was not over yet.
const SETTLED: Duration = Duration::from_millis(60);
/// The right part of a window that stays at its right edge: the scroll bar and the button to close it, at 100 %. What a window
/// grows by is filled from the column before that.
const SIDE: i32 = 48;

struct Job {
    flight: Flight,
    time: Duration,
    /// Told once the picture is on the screen, so that nothing shows of what happens below.
    seen: Sender<()>,
}

enum Ask {
    Fly(Job),
    /// Take a picture of this part of the screen then, as a zoom is likely.
    Ready(Rect, Instant),
    Forget,
}

/// How old a picture may be that was taken ahead: a video goes on in the meantime.
const FRESH: Duration = Duration::from_millis(1500);

pub struct Flights(Sender<Ask>);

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
        if self.0.send(Ask::Fly(Job { flight, time: Duration::from_millis(ms as u64), seen })).is_ok() {
            // Windows may be busy: then the zoom comes first
            _ = answer.recv_timeout(Duration::from_millis(150));
        }
    }

    /// The keys for a zoom are held down: a picture taken ahead lets it begin sooner.
    pub fn ready(&self, area: Rect, wait: Duration) {
        if wanted() {
            _ = self.0.send(Ask::Ready(area, Instant::now() + wait));
        }
    }

    /// The screen is about to change, or no zoom will come.
    pub fn forget(&self) {
        _ = self.0.send(Ask::Forget);
    }
}

/// A tile on its way: its plain colour, what was in it, a column of that drawn out, and its right side.
struct Piece {
    cut: Cut,
    layers: [Layer; 4],
}

/// What everything moves on. There is nothing on it but the pictures, so that the windows below are seen around them.
struct Stage {
    window: HWND,
    flight: Flight,
    time: Duration,
    begun: Instant,
    /// It took over from one that was not over yet.
    hurried: bool,
    /// The whole screen as it was.
    base: Layer,
    /// The desktop between the tiles, and where its picture begins.
    desk: (Layer, (i32, i32)),
    pieces: Vec<Piece>,
    side: i32,
    _picture: Picture,
}

impl Stage {
    fn new(flight: Flight, time: Duration, hurried: bool, picture: Picture) -> Self {
        let ex = WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP;
        let window = window(CLASS, ex, flight.area);
        let base = Layer::new(window, picture.window);
        let shell = unsafe { GetShellWindow() };
        let mut all: RECT = unsafe { zeroed() };
        unsafe { GetWindowRect(shell, &mut all) };
        let side = SIDE * unsafe { GetDpiForWindow(window) } as i32 / 96;
        let desk = (Layer::new(window, shell), (all.left, all.top));
        let pieces = picture.cut(&flight).into_iter().map(|cut| Piece { cut, layers: std::array::from_fn(|_| Layer::new(window, picture.window)) }).collect();
        Self { window, flight, time, begun: Instant::now(), hurried, base, desk, pieces, side, _picture: picture }
    }

    fn done(&self) -> f64 {
        self.begun.elapsed().as_secs_f64() / self.time.as_secs_f64()
    }

    fn draw(&self, t: f64) {
        let a = self.flight.area;
        unsafe { SetLayeredWindowAttributes(self.window, 0, self.flight.alpha(t), LWA_ALPHA) };
        let whole = Rect::new(0, 0, a.w, a.h);
        if self.flight.opens || (self.hurried && self.begun.elapsed() < SETTLED) {
            self.base.show(whole, whole);
        } else {
            self.base.hide();
        }
        // Windows may show some of this one frame before the rest: then the wallpaper must not be seen where there are tiles
        if self.flight.opens {
            self.draw_tiles(t);
            self.draw_desk(t);
        } else {
            self.draw_desk(t);
            self.draw_tiles(t);
        }
    }

    fn draw_desk(&self, t: f64) {
        let a = self.flight.area;
        let r = self.flight.room(t);
        let (desk, (x, y)) = &self.desk;
        desk.show(Rect::new(r.x - x, r.y - y, r.w, r.h), Rect::new(r.x - a.x, r.y - a.y, r.w, r.h));
    }

    fn draw_tiles(&self, t: f64) {
        let a = self.flight.area;
        for Piece { cut, layers: [plain, inside, column, side] } in &self.pieces {
            let r = self.flight.tile(cut.tile, t);
            let to = Rect::new(r.x - a.x, r.y - a.y, r.w, r.h);
            let (w, h) = (cut.at.w.min(to.w), cut.at.h.min(to.h));
            plain.show(cut.patch, to);
            if cut.tile.icons {
                let part = |r: Rect| Rect::new(r.x + (r.w - w) / 2, r.y + (r.h - h) / 2, w, h);
                inside.show(part(cut.at), part(to));
                continue;
            }
            let last = self.side.min(w / 2);
            let first = w - last;
            inside.show(Rect::new(cut.at.x, cut.at.y, first, h), Rect::new(to.x, to.y, first, h));
            column.show(Rect::new(cut.at.right() - last - 1, cut.at.y, 1, h), Rect::new(to.x + first, to.y, to.w - w, h));
            side.show(Rect::new(cut.at.right() - last, cut.at.y, last, h), Rect::new(to.right() - last, to.y, last, h));
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}

fn run(jobs: &Receiver<Ask>) {
    for name in [CLASS, picture::CLASS] {
        let name = wide(name);
        unsafe { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: GetModuleHandleW(null()), lpszClassName: name.as_ptr(), ..zeroed() }) };
    }
    // programs that draw themselves anew keep the PC busy just then
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut picture: Option<Picture> = None;
    let mut due: Option<(Rect, Instant)> = None;
    loop {
        let ask = match due {
            Some((_, at)) => jobs.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => jobs.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match ask {
            Ok(Ask::Fly(job)) => {
                let old = picture.take().filter(|p| p.area == job.flight.area && p.at.elapsed() < FRESH);
                due = fly(jobs, job, old);
            }
            Ok(Ask::Ready(area, at)) => due = Some((area, at)),
            Ok(Ask::Forget) => (picture, due) = (None, None),
            Err(RecvTimeoutError::Timeout) => picture = due.take().map(|d| Picture::take(d.0)),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Until all is over. Returns when to take the next picture.
fn fly(jobs: &Receiver<Ask>, first: Job, mut picture: Option<Picture>) -> Option<(Rect, Instant)> {
    let (mut next, mut now, mut due) = (Some(first), None::<Stage>, None);
    loop {
        while let (None, Ok(ask)) = (&next, jobs.try_recv()) {
            match ask {
                Ask::Fly(job) => next = Some(job),
                Ask::Ready(area, at) => due = Some((area, at)),
                Ask::Forget => due = None,
            }
        }
        if let Some(mut job) = next.take() {
            if let Some(old) = &now {
                let t = old.done();
                old.draw(t);
                unsafe { DwmFlush() }; // the picture shows exactly this
                job.flight.take_over(&old.flight, t);
            }
            let picture = picture.take().unwrap_or_else(|| {
                let new = Picture::take(job.flight.area);
                unsafe { DwmFlush() }; // until then Windows shows nothing of it
                new
            });
            let mut stage = Stage::new(job.flight, job.time, now.is_some(), picture);
            stage.draw(0.0);
            unsafe {
                ShowWindow(stage.window, SW_SHOWNOACTIVATE);
                DwmFlush();
                stage.begun = Instant::now();
                stage.draw(0.0);
                DwmFlush();
            }
            _ = job.seen.send(());
            now = Some(stage); // the old one goes only now
        }
        let stage = now.as_ref()?;
        let t = stage.done();
        stage.draw(t);
        unsafe {
            let mut m: MSG = zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            DwmFlush(); // the next picture of the screen
        }
        if t >= 1.0 {
            return due;
        }
    }
}
