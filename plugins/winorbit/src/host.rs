//! The real window: message loop, modes, Alt+Tab, and the hand-off between map and apps.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::thread::Thread;
use std::time::Instant;

use orbit_core::command::pin_for;
use orbit_core::config::{MAX_TUNE, MIN_TUNE};
use orbit_core::layout::Grip;
use orbit_core::{smooth, AltTabStyle, Command, Config, Side, Target, View, WheelMode, R, V2};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess, INFINITE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::data::ai;
use crate::data::files;
use crate::data::loader::{Loader, Msg, WM_DATA};
use crate::data::telemetry;
use crate::store;
use crate::sys::gfx::{device_lost, Gfx, Surface};
use crate::sys::hook::{self, WM_ALTTAB, WM_ALTTAB_END, WM_OVERVIEW, WM_TOGGLE};
use crate::sys::menu::{item, Entry};
use crate::sys::tray::{Tray, WM_TRAY};
use crate::sys::windows::{self as wins, ThumbReq, Thumbs, WindowList};
use crate::sys::shellkeys::{self, Do};
use crate::sys::{bars, from_wide, keys, settings, shell, snip};
use crate::data::steam::launch_url;
use crate::ui::hud::Action;
use crate::ui::map::Map;
use crate::ui::world::{pin_thing, preview_rect, Body, Spec, Thing};
use crate::ui::{palette, places};

pub const CLASS: PCWSTR = w!("WinOrbitMap");
const HUD_CLASS: PCWSTR = w!("WinOrbitHud");

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// Not on screen. No frames are drawn.
    Hidden,
    /// Covering the whole monitor, taskbar included.
    Shown,
    /// Diving into a window (or fading out); the real window underneath already has focus.
    Leaving { to: Option<Dive> },
    /// Shell mode only: behind all windows, as the desktop.
    Docked,
}

/// The window preview the camera is flying into.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Dive {
    hwnd: isize,
    /// Its preview beside home rather than the one among all windows.
    dock: bool,
}

/// An Alt+Tab in progress.
struct Switching {
    since: Instant,
    /// The user moved the highlight, so letting go means that window.
    picked: bool,
}

/// Holding Alt this long, with the map at rest, means looking around rather than switching.
const HOLD: f64 = 0.6;

thread_local! {
    /// Messages wait here so that no window procedure ever re-enters the host.
    static QUEUE: RefCell<VecDeque<(u32, WPARAM, LPARAM)>> = const { RefCell::new(VecDeque::new()) };
}

static LEAVING: AtomicBool = AtomicBool::new(false);
/// Handle of the pointer to show over the map.
static POINTER: AtomicIsize = AtomicIsize::new(0);
/// The message being handled, 1 while drawing and 0 while waiting, for the log.
static BUSY: AtomicU32 = AtomicU32::new(0);
/// Turns of the main loop so far.
static TURNS: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let queue = || QUEUE.with_borrow_mut(|q| q.push_back((m, w, l)));
    match m {
        WM_ERASEBKGND => return LRESULT(1),
        WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT && POINTER.load(Relaxed) != 0 => {
            SetCursor(HCURSOR(POINTER.load(Relaxed) as _));
            return LRESULT(1);
        }
        // While flying into a window the map is only an afterimage. Clicks must not bring it back.
        WM_MOUSEACTIVATE if LEAVING.load(Relaxed) => return LRESULT(MA_NOACTIVATEANDEAT as isize),
        // Alt must not start the invisible system menu.
        WM_SYSCOMMAND if w.0 & 0xFFF0 == SC_KEYMENU as usize => return LRESULT(0),
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONUP | WM_MBUTTONUP | WM_MOUSEWHEEL
        | WM_KEYDOWN | WM_CHAR | WM_HOTKEY | WM_CLOSE | WM_DROPFILES | WM_ALTTAB..=WM_OVERVIEW | WM_DATA | WM_TRAY => {
            queue();
            return LRESULT(0);
        }
        WM_ACTIVATE | WM_DISPLAYCHANGE => queue(),
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

struct Host {
    hwnd: HWND,
    hud: HWND,
    g: Gfx,
    main: Surface,
    over: Surface,
    map: Map,
    rx: Receiver<Msg>,
    thumbs: Thumbs,
    list: WindowList,
    mode: Mode,
    shell: bool,
    visible: Arc<AtomicBool>,
    sampler: Thread,
    tray: Option<Tray>,
    /// Monitor being covered, in virtual-screen pixels.
    mon: R,
    /// Window that was in front when the map was opened.
    came_from: Option<isize>,
    switching: Option<Switching>,
    last_toggle: Option<Instant>,
    /// Wheel movement not yet turned into a step, and when the last bit of it came.
    wheel: (f64, Instant),
    /// When to glide to the nearest view after scrolling, and whether that was inward.
    settle: Option<(Instant, bool)>,
    /// Shell shortcuts that could not be registered yet, and when to try again.
    keys_left: Vec<usize>,
    keys_retry: Option<(Instant, u32)>,
    /// Previews fade together with the map instead of staying solid.
    soft: bool,
    /// Overall opacity of the map's own pixels.
    fade: f64,
    /// What the HUD surface currently shows, see [`Map::hud_state`].
    hud_shown: Option<u64>,
    press: Option<Press>,
    mouse: V2,
    last_click: Option<(Thing, f64)>,
    undo: Vec<Config>,
    redo: Vec<Config>,
    dirty: bool,
    moving: bool,
    quit: bool,
    last_frame: Instant,
    last_poll: Instant,
    /// Set after losing focus: when to look at who has it now.
    check_focus: Option<Instant>,
}

struct Press {
    at: V2,
    last: V2,
    when: Instant,
    dragging: bool,
    on_hud: bool,
}

pub fn run(shell_mode: bool) -> Result<(), String> {
    let err = |e: windows::core::Error| e.message();
    unsafe {
        // A second launch just opens the running map.
        if let Ok(h) = FindWindowW(CLASS, None) {
            if !h.is_invalid() {
                hook::nudge();
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                return PostMessageW(h, WM_TOGGLE, WPARAM(0), LPARAM(0)).map_err(err);
            }
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut host = Host::new(shell_mode).map_err(err)?;
    host.summon(None);
    host.main_loop();
    Ok(())
}

const ASFW_ANY: u32 = u32::MAX;

fn create_windows() -> windows::core::Result<(HWND, HWND)> {
    unsafe {
        let inst = GetModuleHandleW(None)?.into();
        let class = |name, proc: WNDPROC| {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: proc,
                hInstance: inst,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: name,
                ..Default::default()
            });
        };
        unsafe extern "system" fn passive(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            DefWindowProcW(h, m, w, l)
        }
        class(CLASS, Some(wndproc));
        class(HUD_CLASS, Some(passive));
        // WS_POPUP with exact monitor bounds, never "maximised": a maximised window is limited
        // to the work area, which is what used to leave the taskbar strip visible.
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW,
            CLASS,
            w!("WinOrbit"),
            WS_POPUP,
            0,
            0,
            64,
            64,
            None,
            None,
            inst,
            None,
        )?;
        let hud = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            HUD_CLASS,
            w!("WinOrbit HUD"),
            WS_POPUP,
            0,
            0,
            64,
            64,
            hwnd,
            None,
            inst,
            None,
        )?;
        Ok((hwnd, hud))
    }
}

impl Host {
    fn new(shell_mode: bool) -> windows::core::Result<Host> {
        let (hwnd, hud) = create_windows()?;
        let g = Gfx::new()?;
        let (main, over) = (g.surface(hwnd, 64, 64)?, g.surface(hud, 64, 64)?);
        let (loader, rx) = Loader::new(hwnd);
        let visible = Arc::new(AtomicBool::new(true));
        let out = loader.out.clone();
        let sampler = telemetry::spawn(visible.clone(), move |t| out.send(Msg::Telemetry(t)));
        let (cfg, note) = store::load();
        keys::publish(hwnd, cfg.alt_tab, shell_mode);
        hook::install(hwnd, cfg.alt_tab, shell_mode);
        let admin = cfg.admin_windows;
        let mut map = Map::new(cfg, store::themes(), loader, 64, 64, 1.0);
        if let Some(n) = note {
            map.say(n);
            let _ = store::save(&map.cfg);
        }
        unsafe { DragAcceptFiles(hwnd, true) };
        if admin {
            map.assets.loader.task(|| Msg::Done(keys::start().map(|_| String::new())));
        }
        if shell_mode {
            settings::hide_minimized_stubs();
            bars::watch();
        }
        watch_for_hangs(shell_mode);
        Ok(Host {
            hwnd,
            hud,
            g,
            main,
            over,
            map,
            rx,
            thumbs: Thumbs::new(hwnd),
            list: WindowList::default(),
            mode: Mode::Hidden,
            shell: shell_mode,
            visible,
            sampler,
            tray: (!shell_mode).then(|| Tray::new(hwnd)),
            mon: R::default(),
            came_from: None,
            switching: None,
            last_toggle: None,
            wheel: (0.0, Instant::now()),
            settle: None,
            keys_left: if shell_mode { shellkeys::all() } else { vec![] },
            keys_retry: shell_mode.then(|| (Instant::now(), 0)),
            soft: false,
            fade: 0.0,
            hud_shown: None,
            press: None,
            mouse: V2::default(),
            last_click: None,
            undo: vec![],
            redo: vec![],
            dirty: false,
            moving: false,
            quit: false,
            last_frame: Instant::now(),
            last_poll: Instant::now(),
            check_focus: None,
        })
    }

    // ---- loop -------------------------------------------------------------------------

    fn main_loop(&mut self) {
        while !self.quit {
            let draw = self.mode != Mode::Hidden && (self.moving || self.dirty);
            unsafe {
                // While animating, sleep until the compositor wants the next frame; otherwise
                // until there is input or data. An idle map uses no CPU or GPU.
                let handles = [self.main.ready];
                let (h, ms) = if draw { (Some(&handles[..]), 100) } else { (None, self.idle_ms()) };
                let r = MsgWaitForMultipleObjectsEx(h, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while let Some((m, w, l)) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
                    BUSY.store(m, Relaxed);
                    self.message(m, w, l);
                }
                self.tick();
                hook::answered();
                BUSY.store(1, Relaxed);
                LEAVING.store(matches!(self.mode, Mode::Leaving { .. }), Relaxed);
                if draw && (r == WAIT_OBJECT_0 || r == WAIT_TIMEOUT) {
                    self.frame();
                }
                BUSY.store(0, Relaxed);
                TURNS.fetch_add(1, Relaxed);
            }
        }
        unsafe {
            let _ = ShowWindow(self.hud, SW_HIDE);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn idle_ms(&self) -> u32 {
        if self.settle.is_some() {
            return 20;
        }
        if self.check_focus.is_some() || (self.switching.is_some() && !self.map.staying) {
            return 20;
        }
        match self.mode {
            Mode::Hidden if self.keys_retry.is_some() => 500,
            Mode::Hidden => INFINITE,
            Mode::Docked => 2000,
            _ => self.map.next_change().map_or(500, |s| ((s * 1000.0) as u32).clamp(1, 500)),
        }
    }

    /// Housekeeping that is due regardless of drawing.
    fn tick(&mut self) {
        if self.check_focus.is_some_and(|t| Instant::now() >= t) {
            self.check_focus = None;
            self.focus_moved();
        }
        if let Some((_, inward)) = self.settle.filter(|s| Instant::now() >= s.0) {
            self.settle = None;
            if self.mode == Mode::Shown {
                let at = self.map.aimed(self.mouse);
                self.map.settle_view(at, inward);
                self.moving = true;
            }
        }
        if let Some((_, tries)) = self.keys_retry.filter(|k| Instant::now() >= k.0) {
            // Right after Explorer has gone some keys can still be taken for a moment.
            self.keys_left = shellkeys::register(self.hwnd, &self.keys_left);
            self.keys_retry = (!self.keys_left.is_empty() && tries < 6)
                .then(|| (Instant::now() + std::time::Duration::from_secs(2), tries + 1));
            if self.keys_retry.is_none() && !self.keys_left.is_empty() {
                store::log(&format!("shortcuts used by other programs: {}", shellkeys::names(&self.keys_left)));
            }
        }
        let held = |s: &Switching| !s.picked && s.since.elapsed().as_secs_f64() > HOLD;
        if self.map.cfg.hold_to_stay && !self.map.cam.in_flight() && self.switching.as_ref().is_some_and(held) {
            self.dirty |= !self.map.staying;
            self.map.staying = true;
        }
        if self.mode == Mode::Shown && self.last_poll.elapsed().as_millis() >= 500 {
            self.refresh_windows();
        }
        if self.map.next_change() == Some(0.0) {
            self.dirty = true;
        }
    }

    fn refresh_windows(&mut self) {
        self.last_poll = Instant::now();
        let l = self.list.list();
        self.dirty |= self.map.set_windows(l);
    }

    fn frame(&mut self) {
        let dt = self.last_frame.elapsed().as_secs_f64();
        // The first frame after a rest must not replay the time spent idle.
        let dt = if self.moving { dt.min(0.05) } else { 1.0 / 120.0 };
        self.last_frame = Instant::now();
        self.dirty = false;
        self.moving = self.map.step(dt);
        self.step_mode(dt);
        if self.mode == Mode::Hidden {
            return;
        }
        let begun = Instant::now();
        if let Err(e) = self.render() {
            store::log(&format!("render: {e} (device lost: {})", device_lost(&e)));
            if let Err(e) = self.rebuild_gpu() {
                store::log(&format!("cannot recover the GPU device: {e}"));
                std::process::exit(1); // the watchdog brings back a working desktop
            }
        }
        if self.map.stats.is_some() {
            let f = &mut self.map.frame_ms;
            f.push_back(begun.elapsed().as_secs_f64() * 1e3);
            if f.len() > 120 {
                f.pop_front();
            }
            let (sum, max) = f.iter().fold((0.0, 0.0f64), |a, v| (a.0 + v, a.1.max(*v)));
            self.map.stats = Some((sum / f.len() as f64, max, 1.0 / dt.max(1e-4)));
        }
    }

    fn render(&mut self) -> windows::core::Result<()> {
        let mut want: Vec<ThumbReq> = vec![];
        let bg = self.map.theme_now().bg;
        self.g.begin(&mut self.main, bg)?;
        self.map.draw(&mut self.g, &mut want);
        self.g.end()?;
        let diving = match self.mode {
            Mode::Leaving { to } => to,
            _ => None,
        };
        let fading = self.soft || matches!(self.mode, Mode::Leaving { .. });
        for t in want.iter_mut().filter(|_| fading) {
            if diving != Some(Dive { hwnd: t.hwnd, dock: t.dock }) {
                t.alpha *= self.fade;
            }
        }
        self.g.set_opacity(&mut self.main, self.fade as f32)?;
        if self.mode != Mode::Docked {
            self.g.set_opacity(&mut self.over, self.fade as f32)?;
            let state = self.map.hud_state();
            if state.is_none() || state != self.hud_shown {
                self.g.begin(&mut self.over, [0.0; 4])?;
                self.map.draw_hud(&mut self.g);
                self.g.end()?;
                if self.g.present(&self.over, 0)? {
                    self.hud_shown = state;
                } else {
                    self.dirty = true;
                }
            }
        }
        // Windows shows preview changes right away, but a frame only once the GPU is done with
        // it. Handing over a finished frame together with its previews keeps the two aligned
        // at any speed.
        self.g.finish()?;
        self.dirty |= !self.g.present(&self.main, 1)?;
        self.thumbs.sync(&want);
        Ok(())
    }

    fn rebuild_gpu(&mut self) -> windows::core::Result<()> {
        let (w, h) = self.main.size;
        self.map.assets.reset_gpu();
        self.g = Gfx::new()?;
        self.main = self.g.surface(self.hwnd, w, h)?;
        self.over = self.g.surface(self.hud, w, h)?;
        self.hud_shown = None;
        self.dirty = true;
        Ok(())
    }

    // ---- modes ------------------------------------------------------------------------

    fn step_mode(&mut self, dt: f64) {
        match self.mode {
            Mode::Shown | Mode::Docked => {
                if self.fade < 1.0 {
                    self.fade = (self.fade + dt / 0.13).min(1.0);
                    self.moving = true;
                }
            }
            Mode::Leaving { to } => {
                self.moving = true;
                self.fade = if to.is_some() {
                    1.0 - smooth(0.6, 1.0, self.map.cam.progress())
                } else {
                    (self.fade - dt / 0.14).max(0.0)
                };
                if self.fade <= 0.0 || (to.is_some() && !self.map.cam.in_flight()) {
                    self.left();
                }
            }
            Mode::Hidden => {}
        }
    }

    /// Opens the map. `step` starts an Alt+Tab session.
    ///
    /// The first frame shows the current window's preview exactly where the window is, so
    /// opening the map looks like the camera pulling back from the app itself.
    fn summon(&mut self, step: Option<i32>) {
        let was = self.mode;
        let front = unsafe { GetForegroundWindow() };
        if was != Mode::Shown {
            self.cover_monitor(front);
            self.refresh_windows();
            if was == Mode::Hidden {
                self.map.world.snap();
            }
            let front = front.0 as isize;
            self.came_from = self.map.world.window_preview(front).map(|_| front);
            self.map.fake_thumbs = false;
            self.map.hover = None;
            let style = step.map(|_| self.map.cfg.alt_tab_style).filter(|s| *s != AltTabStyle::Fly);
            let windows = Thing::Cluster("windows".into());
            if let Some((c, lz)) = style.and_then(|_| Some(self.map.framing_of(&windows, self.map.world.rect_of(&windows)?))) {
                // Appears in place. A fade settles forward by a few percent, nothing more.
                let fade = style == Some(AltTabStyle::Fade);
                self.soft = fade;
                self.fade = if fade { 0.0 } else { 1.0 };
                self.map.cam.jump((c, if fade { lz - 0.04 } else { lz }));
            } else if !matches!(was, Mode::Leaving { .. }) {
                self.soft = false;
                match self.window_camera(front, step.is_none()) {
                    Some((c, _)) => self.map.cam.jump(c),
                    None => {
                        self.map.cam.fly_home();
                        while self.map.cam.step(0.1) {}
                    }
                }
                self.fade = 0.0;
            }
            self.mode = Mode::Shown;
            self.visible.store(true, Relaxed);
            self.sampler.unpark();
            self.map.refresh_recents();
            self.map.tick_clock();
            self.dirty = true;
            self.last_frame = Instant::now();
            self.frame(); // so the first visible frame is current
            self.raise();
        }
        match step {
            Some(d) => {
                let order: Vec<isize> = self.map.src.windows.iter().map(|w| w.hwnd).collect();
                if order.is_empty() {
                    self.map.cam.fly_home();
                } else {
                    let start = self.came_from.and_then(|c| order.iter().position(|h| *h == c)).map_or(-1, |i| i as i32);
                    let start = if start < 0 && d < 0 { 0 } else { start };
                    self.map.selected = Some(order[(start + d).rem_euclid(order.len() as i32) as usize]);
                    self.map.staying = false;
                    self.switching = Some(Switching { since: Instant::now(), picked: false });
                    self.map.fly_to(&Thing::Cluster("windows".into()));
                }
            }
            None => self.map.cam.fly_home(),
        }
        self.moving = true;
    }

    fn raise(&self) {
        let r = self.mon;
        unsafe {
            for h in [self.hwnd, self.hud] {
                let _ = SetWindowPos(
                    h,
                    HWND_TOPMOST,
                    r.x as i32,
                    r.y as i32,
                    r.w as i32,
                    r.h as i32,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            if !SetForegroundWindow(self.hwnd).as_bool() {
                hook::nudge();
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    /// Sizes everything to the full bounds of the monitor the user is working on.
    fn cover_monitor(&mut self, front: HWND) {
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let (r, _) = if front.is_invalid() || front == self.hwnd {
                wins::monitor_at(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY))
            } else {
                wins::monitor_rects(front)
            };
            if r == self.mon || r.w < 1.0 {
                return;
            }
            self.mon = r;
            for h in [self.hwnd, self.hud] {
                let _ = SetWindowPos(h, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOACTIVATE | SWP_NOZORDER);
            }
            let s = GetDpiForWindow(self.hwnd).max(96) as f64 / 96.0;
            let (w, h) = (r.w as u32, r.h as u32);
            let resized = self.g.resize(&mut self.main, w, h).and_then(|_| self.g.resize(&mut self.over, w, h));
            if let Err(e) = resized {
                store::log(&format!("resize: {e}"));
                self.main.size = (w, h);
                let _ = self.rebuild_gpu();
            }
            self.map.resize(w, h, s);
        }
    }

    /// Camera for which a window's preview covers the window itself. With `dock`, the preview
    /// beside home is used if the window has one.
    fn window_camera(&self, hwnd: isize, dock: bool) -> Option<((V2, f64), Dive)> {
        let world = &self.map.world;
        let beside = world.dock_of(hwnd).filter(|_| dock).map(|(i, w)| (preview_rect(i.goal, w), w));
        let dive = Dive { hwnd, dock: beside.is_some() };
        let (world, win) = beside.or_else(|| world.window_preview(hwnd))?;
        let r = win.rect;
        let local = R::new(r.x - self.mon.x, r.y - self.mon.y, r.w, r.h);
        (!win.minimized && local.intersects(&self.map.vp)).then(|| (self.map.cam.aligning(world, local), dive))
    }

    /// Closes the map by flying into a window. The window gets focus right away, so typing
    /// goes to it while the camera is still landing.
    fn leave(&mut self, to: Option<isize>, activate: bool) {
        self.leave_by(to, activate, AltTabStyle::Fly, true);
    }

    /// `style` is how to get there; `dock` prefers the window's preview beside home.
    fn leave_by(&mut self, to: Option<isize>, activate: bool, style: AltTabStyle, dock: bool) {
        if self.mode != Mode::Shown {
            return;
        }
        let to = to.filter(|h| self.map.world.window_preview(*h).is_some());
        if to.is_none() && self.shell && activate {
            self.map.cam.fly_home();
            return; // nothing to go to; the map is the desktop
        }
        self.map.palette.close();
        self.map.menu.open = false;
        self.map.search();
        self.map.selected = None;
        self.end_switching();
        let cam = to.filter(|_| style == AltTabStyle::Fly).and_then(|h| self.window_camera(h, dock));
        self.mode = Mode::Leaving { to: cam.map(|c| c.1) };
        if let Some((c, _)) = cam {
            self.map.cam.fly_scaled(c, 1.45);
        }
        if let (Some(h), true) = (to, activate) {
            wins::activate(h);
        }
        if style == AltTabStyle::Instant {
            self.left();
        }
        self.moving = true;
    }

    fn end_switching(&mut self) {
        self.switching = None;
        self.dirty |= std::mem::take(&mut self.map.staying);
    }

    fn left(&mut self) {
        self.soft = false;
        self.settle = None;
        self.thumbs.sync(&[]);
        self.map.hover = None;
        self.press = None;
        self.map.drop_block(false);
        unsafe {
            let _ = ShowWindow(self.hud, SW_HIDE);
            if self.shell {
                self.mode = Mode::Docked;
                self.map.fake_thumbs = true;
                self.map.cam.fly_home();
                while self.map.cam.step(0.1) {}
                let _ = SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                self.dirty = true;
            } else {
                self.mode = Mode::Hidden;
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.visible.store(false, Relaxed);
    }

    /// Something else took the foreground, e.g. an app we launched or a dialog.
    fn focus_moved(&mut self) {
        let front = unsafe { GetForegroundWindow() };
        if self.mode != Mode::Shown || front.is_invalid() || front == self.hwnd {
            return;
        }
        self.refresh_windows();
        let topmost = unsafe { GetWindowLongW(front, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 };
        let known = self.map.world.window_preview(front.0 as isize).is_some();
        // Topmost popups (PowerToys, volume, IME) float above the map; leave it open for them.
        if known || !topmost {
            self.leave(known.then_some(front.0 as isize), false);
            if self.mode == Mode::Shown {
                self.mode = Mode::Leaving { to: None };
            }
            self.moving = true;
        }
    }

    // ---- input ------------------------------------------------------------------------

    fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) {
        let pos = || V2 { x: (l.0 & 0xFFFF) as i16 as f64, y: (l.0 >> 16 & 0xFFFF) as i16 as f64 };
        match m {
            WM_DATA => {
                while let Ok(m) = self.rx.try_recv() {
                    match self.map.accept(m) {
                        Ok(changed) => self.dirty |= changed,
                        Err(Msg::Plan(p)) => self.apply_plan(p),
                        Err(Msg::Done(Ok(s))) if s.is_empty() => {}
                        Err(Msg::Picture(Some(path))) => {
                            self.run(Command::Wallpaper { path: Some(path) });
                            if self.mode == Mode::Hidden {
                                self.summon(None);
                            }
                        }
                        Err(Msg::Done(r)) => self.say(r.unwrap_or_else(|e| e)),
                        Err(Msg::AdminWindows(on, r)) => {
                            if r.is_ok() {
                                let cfg = Config { admin_windows: on, ..self.map.cfg.clone() };
                                self.edit(cfg);
                            }
                            self.say(r.unwrap_or_else(|e| e));
                        }
                        Err(_) => {}
                    }
                }
            }
            WM_TOGGLE => {
                // The elevated listener and our own hook can both report the same key press.
                if self.last_toggle.is_some_and(|t| t.elapsed().as_millis() < 60) {
                    return;
                }
                self.last_toggle = Some(Instant::now());
                match self.mode {
                    Mode::Shown => self.leave(self.came_from, true),
                    _ => self.summon(None),
                }
            }
            WM_ALTTAB => {
                let d = w.0 as isize as i32;
                match (self.mode, self.map.selected) {
                    (Mode::Shown, Some(sel)) => {
                        let order: Vec<isize> = self.map.src.windows.iter().map(|w| w.hwnd).collect();
                        let i = order.iter().position(|h| *h == sel).unwrap_or(0) as i32;
                        self.map.staying = false;
                        if let Some(s) = &mut self.switching {
                            s.picked = true;
                        }
                        if !order.is_empty() {
                            self.map.selected = Some(order[(i + d).rem_euclid(order.len() as i32) as usize]);
                        }
                        self.dirty = true;
                    }
                    _ => self.summon(Some(d)),
                }
            }
            WM_ALTTAB_END => {
                if let Some(sel) = self.map.selected.take() {
                    if w.0 != 1 || !self.map.staying {
                        let to = if w.0 == 1 { Some(sel) } else { self.came_from };
                        self.leave_by(to, true, self.map.cfg.alt_tab_style, false);
                    }
                    self.end_switching();
                    self.dirty = true;
                }
            }
            WM_HOTKEY => {
                if let Some(what) = shellkeys::action(w.0) {
                    self.shell_key(what);
                }
            }
            WM_OVERVIEW => {
                if self.mode == Mode::Shown {
                    self.leave(self.came_from, true);
                } else {
                    self.summon(None);
                    self.map.fly_to(&Thing::Cluster("windows".into()));
                }
            }
            WM_TRAY => match l.0 as u32 {
                WM_LBUTTONUP => self.summon(None),
                WM_RBUTTONUP => self.quit |= self.tray.as_ref().is_some_and(Tray::menu),
                _ => {}
            },
            WM_ACTIVATE => {
                if w.0 & 0xFFFF == 0 {
                    if self.mode == Mode::Shown && self.map.selected.is_none() {
                        self.check_focus = Some(Instant::now() + std::time::Duration::from_millis(80));
                    }
                } else if self.mode == Mode::Docked {
                    self.mode = Mode::Shown;
                    self.map.fake_thumbs = false;
                    self.visible.store(true, Relaxed);
                    self.sampler.unpark();
                    self.refresh_windows();
                    self.raise();
                    self.dirty = true;
                }
            }
            WM_DISPLAYCHANGE => {
                self.mon = R::default();
                if self.mode != Mode::Hidden {
                    self.cover_monitor(self.hwnd);
                    self.map.world.snap();
                    self.map.cam.fly_home();
                    self.moving = true;
                }
            }
            WM_CLOSE => {
                if !self.shell {
                    self.quit = true;
                }
            }
            WM_DROPFILES => self.dropped(HDROP(w.0 as _)),
            _ if self.mode != Mode::Shown => {}
            WM_MOUSEMOVE => self.mouse_move(pos()),
            WM_LBUTTONDOWN => {
                let at = pos();
                if self.map.menu.open && !self.map.over_menu(at) {
                    // A click elsewhere only closes it.
                    self.map.menu.open = false;
                    self.moving = true;
                    return;
                }
                unsafe { SetCapture(self.hwnd) };
                self.settle = None;
                let on_hud = self.map.over_hud(at);
                self.press = Some(Press { at, last: at, when: Instant::now(), dragging: false, on_hud });
            }
            WM_LBUTTONUP => self.mouse_up(pos()),
            WM_LBUTTONDBLCLK => {
                // The first click already started flying, so the cursor may be over something
                // else by now. The double-click still means the thing that was clicked.
                let recent = self.last_click.take().filter(|c| self.map.now - c.1 < 0.6);
                if let Some((t, _)) = recent {
                    self.act(Action::Open(t));
                }
            }
            WM_RBUTTONUP => {
                self.moving = true;
                if std::mem::take(&mut self.map.menu.open) && self.map.over_hud(pos()) {
                    return;
                }
                if self.item_menu(pos()) {
                    return;
                }
                if !self.map.up() {
                    self.leave(self.came_from, true);
                }
                self.moving = true;
            }
            WM_MBUTTONUP => {
                if let Some(Thing::Window(h)) = self.map.hit(pos()).and_then(|h| h.thing.clone()) {
                    self.act(Action::Close(h));
                }
            }
            WM_MOUSEWHEEL => {
                const SHIFT: usize = 4;
                self.wheel((w.0 >> 16) as u16 as i16 as f64 / 120.0, w.0 & SHIFT != 0)
            }
            WM_KEYDOWN => self.key(VIRTUAL_KEY(w.0 as u16)),
            WM_CHAR => self.char(w.0 as u16),
            _ => {}
        }
    }

    /// The shortcuts Explorer would handle.
    fn shell_key(&mut self, what: Do) {
        let front = unsafe { GetForegroundWindow() };
        let in_front = front != self.hwnd && !matches!(self.mode, Mode::Shown | Mode::Docked);
        let task = |f: fn() -> Msg| self.map.assets.loader.task(f);
        let silent = || Msg::Done(Ok(String::new()));
        let link = |s: &str| Thing::Link(Target::Open { command: s.into(), args: vec![] });
        match what {
            Do::Explorer => self.open(Thing::Link(places::file_explorer())),
            Do::Settings => self.open(Thing::Link(places::settings())),
            Do::Open(target) => self.open(link(target)),
            Do::Run => task(|| {
                shellkeys::run_dialog();
                Msg::Done(Ok(String::new()))
            }),
            Do::Search | Do::Options => {
                if self.mode != Mode::Shown {
                    self.summon(None);
                }
                self.act(if what == Do::Search { Action::Search } else { Action::Options });
            }
            Do::Desktop => match self.mode {
                Mode::Shown => self.leave(self.came_from, true),
                _ => self.summon(None),
            },
            Do::MinimizeAll => shellkeys::minimize_all(self.map.src.windows.iter().map(|w| w.hwnd)),
            Do::Snip => self.screenshot(0, false),
            Do::Screenshot => self.screenshot(0, true),
            Do::Tile(to) if in_front => {
                let h = front.0 as isize;
                self.map.assets.loader.task(move || {
                    shellkeys::tile(h, to);
                    silent()
                })
            }
            Do::Tile(_) => {}
            Do::Volume(step) => self.map.assets.loader.task(move || Msg::Done(shellkeys::volume(step))),
            Do::Media(m) => self.map.assets.loader.task(move || {
                shellkeys::media(m);
                silent()
            }),
            Do::Pin(n) => {
                if let Some(t) = self.map.cfg.pins.get(n).map(|p| pin_thing(&p.target)) {
                    self.open(t);
                }
            }
        }
    }

    fn screenshot(&mut self, delay: u32, whole: bool) {
        if let Err(e) = snip::launch(delay, whole) {
            self.say(e);
        }
    }

    /// Shows what dragging here would do.
    fn point(&mut self, p: V2) {
        let shape = match self.map.grip(p) {
            None => IDC_ARROW,
            Some(Grip::Move) => IDC_SIZEALL,
            Some(Grip::Edge(0, _)) => IDC_SIZENS,
            Some(Grip::Edge(_, 0)) => IDC_SIZEWE,
            Some(Grip::Edge(x, y)) => if x == y { IDC_SIZENWSE } else { IDC_SIZENESW },
        };
        unsafe {
            let c = LoadCursorW(None, shape).unwrap_or_default();
            if POINTER.swap(c.0 as isize, Relaxed) != c.0 as isize {
                SetCursor(c);
            }
        }
    }

    fn mouse_move(&mut self, p: V2) {
        self.mouse = p;
        self.point(p);
        if let Some(pr) = &mut self.press {
            if !pr.dragging && !pr.on_hud && p.dist(pr.at) > 5.0 * self.map.s {
                pr.dragging = true;
                self.map.take(pr.at);
            }
            if pr.dragging && self.map.holding() {
                let snap = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                self.map.carry(V2 { x: p.x - pr.at.x, y: p.y - pr.at.y }, snap);
                self.moving = true;
                return;
            }
            if pr.dragging {
                let dt = pr.when.elapsed().as_secs_f64();
                self.map.cam.drag(p.x - pr.last.x, p.y - pr.last.y, dt);
                (pr.last, pr.when) = (p, Instant::now());
                self.moving = true;
                return;
            }
        }
        if self.map.menu.open {
            self.dirty |= self.map.point_menu(p);
            return;
        }
        let over = self.map.hit(p).and_then(|h| h.thing.clone());
        if over != self.map.hover {
            self.map.hover = over;
            self.dirty = true;
        }
    }

    fn mouse_up(&mut self, p: V2) {
        unsafe {
            let _ = ReleaseCapture();
        }
        let Some(pr) = self.press.take() else { return };
        if self.map.holding() {
            if let Some(cfg) = self.map.drop_block(true) {
                self.edit(cfg);
            }
            self.moving = true;
            return;
        }
        if pr.dragging {
            self.map.cam.end_drag(pr.when.elapsed().as_secs_f64());
            self.moving = true;
            return;
        }
        let Some((act, thing, rect)) = self.map.hit(p).map(|h| (h.act.clone(), h.thing.clone(), h.rect)) else { return };
        // These already open on a single click; a double-click must not open them twice.
        let opens = |t: &Thing| matches!(t, Thing::App(_) | Thing::Link(_) | Thing::Dock(_) | Thing::Window(_));
        self.last_click = thing.filter(|t| !opens(t)).map(|t| (t, self.map.now));
        match act {
            // Go to the very card that was clicked: a game can be on several shelves.
            Action::Primary(t) if !opens(&t) => {
                self.map.fly_to_rect(&t, self.map.cam.to_world(rect));
                self.moving = true;
            }
            act => self.act(act),
        }
    }

    fn wheel(&mut self, notches: f64, sideways: bool) {
        if self.map.palette.open {
            return self.move_selection(if notches > 0.0 { -1 } else { 1 });
        }
        if sideways {
            self.map.neighbour(if notches > 0.0 { -1 } else { 1 });
            self.moving = true;
            return;
        }
        if self.map.menu.open {
            if self.map.over_menu(self.mouse) {
                return;
            }
            self.map.menu.open = false;
        }
        let now = Instant::now();
        let inward = notches > 0.0;
        let free = self.map.cfg.wheel_mode == WheelMode::Free;
        let at = if free { self.mouse } else { self.map.aimed(self.mouse) };
        match self.map.cfg.wheel_mode {
            WheelMode::Free => {}
            WheelMode::Settle => self.settle = Some((now + std::time::Duration::from_millis(170), inward)),
            WheelMode::Step => {
                // Touchpads send many small movements, which add up to one step.
                let (sum, last) = self.wheel;
                let fresh = last.elapsed().as_millis() > 350 || (sum > 0.0) != inward;
                let sum = if fresh { notches } else { sum + notches };
                self.wheel = (sum, now);
                if sum.abs() < 0.99 {
                    return;
                }
                self.wheel.0 = 0.0;
                self.moving = true;
                if !self.map.step_view(at, inward) && inward {
                    self.enter_window_at(at, 0.4);
                }
                return;
            }
        }
        self.map.limit_zoom(at);
        self.map.cam.wheel(notches * 0.34 * self.map.cfg.wheel_zoom, at);
        self.moving = true;
        // Zooming into a window far enough enters it.
        if inward {
            self.enter_window_at(at, 0.72);
        }
    }

    /// Enters the window whose preview is at this point if it covers this much of the view.
    fn enter_window_at(&mut self, p: V2, cover: f64) {
        let Some(h) = self.map.hits.iter().rev().find(|h| h.rect.contains(p)) else { return };
        if let (Some(t), true) = (h.thing.clone(), h.rect.w > self.map.vp.w * cover) {
            if let Some(w) = self.window_of(&t) {
                self.leave_by(Some(w), true, AltTabStyle::Fly, matches!(t, Thing::Dock(_)));
            }
        }
    }

    fn move_selection(&mut self, d: i32) {
        let p = &mut self.map.palette;
        if !p.found.is_empty() {
            p.sel = (p.sel as i32 + d).rem_euclid(p.found.len() as i32) as usize;
            self.dirty = true;
        }
    }

    fn key(&mut self, k: VIRTUAL_KEY) {
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        self.dirty = true;
        if ctrl {
            match k {
                VK_K => self.act(Action::Search),
                VK_P => {
                    self.map.palette.open_with("pin ");
                    self.map.search();
                }
                VK_V => {
                    if let Some(t) = clipboard_text() {
                        self.map.palette.open = true;
                        self.map.palette.text.push_str(t.lines().next().unwrap_or("").trim());
                        self.map.search();
                    }
                }
                VK_E => self.act(Action::Open(Thing::Link(places::file_explorer()))),
                VK_I => self.act(Action::Open(Thing::Link(places::settings()))),
                VK_D => {
                    if let Some(pin) = self.hovered().and_then(|s| palette::pin_of(&s, &self.map.src.apps)) {
                        self.run(Command::Pin { pin });
                    }
                }
                VK_Z => self.run(Command::Undo),
                VK_Y => self.run(Command::Redo),
                VK_Q => self.quit = true,
                _ => {}
            }
            return;
        }
        if self.map.menu.open {
            self.moving = true;
            let menu = &mut self.map.menu;
            match k {
                VK_UP => menu.step(-1),
                VK_DOWN | VK_TAB => menu.step(1),
                VK_LEFT if !menu.nested() => {}
                VK_ESCAPE | VK_LEFT | VK_BACK => {
                    menu.back();
                }
                VK_RETURN | VK_RIGHT => {
                    let act = menu.sel.and_then(|i| if i == usize::MAX { Some(Action::MenuBack) } else { menu.choose(i) });
                    if let Some(a) = act {
                        self.act(a);
                    }
                }
                _ => {}
            }
            return;
        }
        if self.map.palette.open {
            match k {
                VK_ESCAPE => {
                    self.map.palette.close();
                    self.map.search();
                }
                VK_UP => self.move_selection(-1),
                VK_DOWN => self.move_selection(1),
                VK_TAB => {
                    // Show it on the map instead of opening it.
                    let at = self.map.palette.found.get(self.map.palette.sel).and_then(|f| f.at.clone());
                    if let Some(t) = at {
                        self.map.palette.close();
                        self.map.search();
                        self.map.fly_to(&t);
                        self.map.hover = Some(t);
                    }
                }
                VK_RETURN => {
                    if let Some(f) = self.map.palette.found.get(self.map.palette.sel) {
                        let act = f.act.clone();
                        self.act(act);
                    }
                }
                _ => {}
            }
            return;
        }
        match k {
            VK_ESCAPE if self.map.holding() => {
                self.map.drop_block(false);
                self.press = None;
            }
            VK_ESCAPE | VK_BACK => {
                if !self.map.up() && k == VK_ESCAPE {
                    self.leave(self.came_from, true);
                }
            }
            VK_HOME => self.map.cam.fly_home(),
            VK_PRIOR => self.map.neighbour(-1),
            VK_NEXT => self.map.neighbour(1),
            VK_LEFT => self.step_focus(-1.0, 0.0),
            VK_RIGHT => self.step_focus(1.0, 0.0),
            VK_UP => self.step_focus(0.0, -1.0),
            VK_DOWN => self.step_focus(0.0, 1.0),
            VK_RETURN => {
                if let Some(t) = self.map.hover.clone() {
                    // Enter goes to it; Enter again, once there, opens it.
                    let big = self.map.hits.iter().any(|h| h.thing.as_ref() == Some(&t) && h.rect.h > self.map.vp.h * 0.6);
                    self.act(if big { Action::Open(t) } else { Action::Primary(t) });
                }
            }
            VK_DELETE => self.unpin_hovered(),
            VK_TAB => {
                let i = self.map.themes.iter().position(|t| t.id == self.map.cfg.theme).unwrap_or(0);
                let id = self.map.themes[(i + 1) % self.map.themes.len()].id.clone();
                self.run(Command::Theme { id });
            }
            VK_F12 => {
                self.map.stats = if self.map.stats.is_some() { None } else { Some((0.0, 0.0, 0.0)) };
            }
            _ => {}
        }
        self.moving = true;
    }

    /// Moves the highlight to the nearest item in a direction.
    fn step_focus(&mut self, dx: f64, dy: f64) {
        let item = |t: &Thing| !matches!(t, Thing::Cluster(_) | Thing::Shelf(_) | Thing::Hub);
        let cands: Vec<(R, &Thing)> = self
            .map
            .hits
            .iter()
            .filter_map(|h| Some((h.rect, h.thing.as_ref().filter(|t| item(t))?)))
            .filter(|(r, _)| r.w > 24.0 && r.intersects(&self.map.vp))
            .collect();
        let from = self
            .map
            .hover
            .as_ref()
            .and_then(|t| cands.iter().find(|c| c.1 == t))
            .map_or(self.map.vp.center(), |c| c.0.center());
        let cost = |r: &R| {
            let c = r.center();
            let (x, y) = (c.x - from.x, c.y - from.y);
            let along = x * dx + y * dy;
            let across = (x * dy).abs() + (y * dx).abs();
            (along > 2.0).then_some(along + across * 2.5)
        };
        let best = cands.iter().filter_map(|(r, t)| Some((cost(r)?, *t))).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, t)) = best {
            self.map.hover = Some(t.clone());
        }
    }

    fn char(&mut self, c: u16) {
        let Some(ch) = char::from_u32(c as u32) else { return };
        self.dirty = true;
        if self.map.menu.open {
            // Typing goes on to the search; Enter, Esc and Backspace were for the menu.
            if ch.is_control() || ch == ' ' {
                return;
            }
            self.map.menu.open = false;
        }
        let p = &mut self.map.palette;
        match ch {
            '\u{8}' if p.open => {
                if p.text.pop().is_none() {
                    p.close();
                }
            }
            '1'..='3' if !p.open => {
                let view = View::ALL[ch as usize - '1' as usize];
                return self.run(Command::View { view });
            }
            c if c.is_control() || (!p.open && c == ' ') => return,
            c => {
                p.open = true;
                p.text.push(c);
                p.sel = 0;
            }
        }
        self.map.search();
    }

    fn dropped(&mut self, h: HDROP) {
        let mut cfg = self.map.cfg.clone();
        let mut n = 0;
        unsafe {
            for i in 0..DragQueryFileW(h, u32::MAX, None) {
                let mut buf = [0u16; 1024];
                DragQueryFileW(h, i, Some(&mut buf));
                let path = from_wide(&buf);
                n += cfg.pin(pin_for(&path, std::path::Path::new(&path).is_dir())) as usize;
            }
            DragFinish(h);
        }
        if n > 0 {
            self.edit(cfg);
            self.say(format!("Pinned {}", crate::ui::plural(n, "item")));
        }
    }

    fn unpin_hovered(&mut self) {
        let Some(t) = self.map.hover.clone() else { return };
        if let Thing::Dock(command) = t {
            return self.run(Command::Undock { command: command.to_string() });
        }
        let mut cfg = self.map.cfg.clone();
        cfg.pins.retain(|p| pin_thing(&p.target) != t);
        if cfg.pins.len() < self.map.cfg.pins.len() {
            self.edit(cfg);
            self.say("Unpinned. Ctrl+Z to undo");
        }
    }

    // ---- actions ----------------------------------------------------------------------

    fn say(&mut self, s: impl Into<String>) {
        self.map.say(s);
        self.moving = true;
    }

    fn act(&mut self, a: Action) {
        self.moving = true;
        let from_palette = self.map.palette.open && a != Action::Search;
        if from_palette {
            self.map.palette.close();
            self.map.search();
        }
        match a {
            Action::Primary(Thing::Window(h)) | Action::Open(Thing::Window(h)) => {
                self.leave_by(Some(h), true, AltTabStyle::Fly, false)
            }
            Action::Primary(t @ Thing::Dock(_)) => match self.window_of(&t) {
                Some(h) => self.leave(Some(h), true),
                None => self.open(t),
            },
            Action::Primary(t @ Thing::App(_)) => {
                let running = self.map.world.items().find(|i| i.spec.thing == t).and_then(|i| match i.spec.body {
                    Body::App { running, .. } => running,
                    _ => None,
                });
                // Ctrl opens another instance.
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                match running.filter(|_| !ctrl) {
                    Some(h) => self.leave(Some(h), true),
                    None => self.open(t),
                }
            }
            Action::Primary(t @ Thing::Link(_)) => self.open(t),
            Action::Primary(t) => {
                self.map.fly_to(&t);
            }
            Action::Open(t) => self.open(t),
            Action::Close(h) => {
                wins::close(h);
                self.last_poll = Instant::now() - std::time::Duration::from_millis(350);
            }
            Action::Terminal(dir) => {
                self.map.assets.loader.task(move || Msg::Done(shell::terminal(&dir).map(|_| "Opening terminal".into())))
            }
            Action::Fly(r) => self.map.cam.fly(self.map.cam.framing(r, 0.9)),
            Action::Home => self.map.cam.fly_home(),
            Action::Run(c) => self.run(c),
            Action::Ask(q) => {
                self.say("Asking AI…");
                self.map.assets.loader.task(move || Msg::Plan(ai::ask(&q)));
            }
            Action::Scale(id, k) => {
                if let Some(cfg) = self.map.scale_block(&id, k) {
                    self.edit(cfg);
                }
            }
            Action::ResetBlock(id) => {
                let mut cfg = self.map.cfg.clone();
                if cfg.unplace(&id) {
                    self.edit(cfg);
                }
            }
            Action::PickWallpaper => {
                // The map would cover the dialog. It comes back with the choice.
                if self.mode == Mode::Shown {
                    self.leave(self.came_from, true);
                }
                self.map.assets.loader.task(|| Msg::Picture(shell::pick_image()));
            }
            Action::WindowsWallpaper(p) => {
                self.map.assets.loader.task(move || Msg::Done(settings::set_windows_wallpaper(&p)))
            }
            Action::Unpin => self.unpin_hovered(),
            Action::Type(text) => {
                self.map.palette.open_with(text);
                self.map.search();
            }
            Action::Options => self.map.toggle_options(),
            Action::MenuBack => {
                self.map.menu.back();
            }
            Action::MenuRow(i) => {
                if let Some(a) = self.map.menu.choose(i) {
                    self.act(a);
                }
            }
            Action::Search => {
                if !self.map.palette.open {
                    self.map.palette.open_with("");
                    self.map.search();
                }
            }
        }
    }

    fn open(&mut self, t: Thing) {
        let name = self.map.world.items().find(|i| i.spec.thing == t).map(|i| i.spec.title.clone());
        let (target, args) = match t {
            Thing::App(id) => (format!(r"shell:AppsFolder\{id}"), vec![]),
            Thing::Folder(p) | Thing::File(p) => (p.to_string(), vec![]),
            Thing::Game(id) => (launch_url(id), vec![]),
            Thing::Link(Target::Open { command, args }) => (command, args),
            Thing::Link(Target::Folder { path }) => (path, vec![]),
            Thing::Link(Target::PowerToys) => return self.run(Command::PowerToys),
            Thing::Dock(command) => (command.to_string(), vec![]),
            Thing::Window(_) | Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_) => return,
        };
        // Snipping Tool's capture depends on ShellAppRuntime being healthy. Ours always works.
        if self.shell && target.contains("Microsoft.ScreenSketch_") {
            return self.run(Command::Screenshot);
        }
        let name = name.unwrap_or_else(|| target.rsplit('\\').next().unwrap_or(&target).to_string());
        // ShellExecute can take seconds (network paths, UAC), so never on this thread. When
        // the new window takes focus, `focus_moved` flies into it.
        self.map.assets.loader.task(move || Msg::Done(shell::open(&target, &args).map(|_| format!("Opening {name}"))));
    }

    fn hovered(&self) -> Option<Spec> {
        let t = self.map.hover.as_ref()?;
        self.map.world.items().find(|i| i.spec.thing == *t).map(|i| i.spec.clone())
    }

    /// The open window a card stands for.
    fn window_of(&self, t: &Thing) -> Option<isize> {
        if let Thing::Window(h) = t {
            return Some(*h);
        }
        self.map.world.items().find(|i| i.spec.thing == *t).and_then(|i| match &i.spec.body {
            Body::Window(w) => Some(w.hwnd),
            _ => None,
        })
    }

    /// Right-click menu of the card under the cursor. False when there is none, or when the
    /// card fills the view, where a right-click means "back".
    fn item_menu(&mut self, p: V2) -> bool {
        let vp = self.map.vp;
        let on_block = |t: Option<&Thing>| matches!(t, Some(Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)));
        if on_block(self.map.hit(p).and_then(|h| h.thing.as_ref())) {
            let Some(id) = self.map.block(p) else { return false };
            let moved = self.map.cfg.place_of(&id).is_some();
            let mut m = vec![item("Larger", Action::Scale(id.clone(), 1.2)), item("Smaller", Action::Scale(id.clone(), 1.0 / 1.2))];
            if moved {
                m.push(item("Reset size and position", Action::ResetBlock(id)));
            }
            m.push(Entry::Line);
            m.push(item("Reset all blocks", Action::Run(Command::ResetBlocks)));
            self.map.menu.open(p, false, m);
            return true;
        }
        let Some((t, r)) = self.map.hit(p).and_then(|h| Some((h.thing.clone()?, h.rect))) else { return false };
        if r.w > vp.w * 0.6 || r.h > vp.h * 0.6 || matches!(t, Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)) {
            return false;
        }
        let known = self.map.world.items().find(|i| i.spec.thing == t).map(|i| i.spec.clone());
        // Cards inside folders are not part of the world itself.
        let spec = known.or_else(|| match &t {
            Thing::Folder(path) | Thing::File(path) => Some(Spec {
                title: path.rsplit('\\').next().unwrap_or(path).into(),
                thing: t.clone(),
                sub: String::new(),
                icon: None,
                body: Body::Link,
                shelf: None,
            }),
            _ => None,
        });
        let Some(spec) = spec else { return false };
        let cfg = &self.map.cfg;
        let apps = &self.map.src.apps;
        let mut m = vec![item(if self.window_of(&t).is_some() { "Go to window" } else { "Open" }, Action::Primary(t.clone()))];
        if matches!(t, Thing::Folder(_) | Thing::File(_) | Thing::Game(_)) {
            m[0] = item("Open", Action::Open(t.clone()));
        }
        if let Thing::Folder(p) = &t {
            m.push(item("Open terminal here", Action::Terminal(p.clone())));
        }
        m.push(Entry::Line);
        let pinned = cfg.pins.iter().any(|p| pin_thing(&p.target) == t);
        if pinned {
            m.push(item("Unpin", Action::Unpin));
        } else if let Some(pin) = palette::pin_of(&spec, apps) {
            m.push(item("Pin", Action::Run(Command::Pin { pin: pin.clone() })));
            if !cfg.groups.is_empty() {
                let into = |g: &String| {
                    let pin = orbit_core::Pin { group: Some(g.clone()), ..pin.clone() };
                    item(g.clone(), Action::Run(Command::Pin { pin }))
                };
                m.push(Entry::Sub("Pin to group".into(), cfg.groups.iter().map(into).collect()));
            }
        }
        for side in [Side::Left, Side::Right] {
            if let Some(dock) = palette::dock_of(&spec, side, apps) {
                let on = cfg.docks.iter().any(|d| d.side == side && d.command == dock.command);
                let label = format!("Always show on the {}", side.label());
                let c = if on { Command::Undock { command: dock.command } } else { Command::Dock { dock } };
                m.push(Entry::Item(label, on, Action::Run(c)));
            }
        }
        if let Thing::File(p) = &t {
            if files::is_picture(p) {
                m.push(Entry::Line);
                m.push(item("Set as WinOrbit wallpaper", Action::Run(Command::Wallpaper { path: Some(p.to_string()) })));
                m.push(item("Set as Windows wallpaper", Action::WindowsWallpaper(p.clone())));
            }
        }
        if let Some(h) = self.window_of(&t) {
            m.push(Entry::Line);
            m.push(item("Close window", Action::Close(h)));
        }
        self.map.hover = Some(t);
        self.map.menu.open(p, false, m);
        true
    }

    fn apply_plan(&mut self, p: Result<ai::Plan, String>) {
        match p {
            Ok(plan) => {
                for c in plan.commands {
                    self.run(c);
                }
                self.say(plan.explanation);
            }
            Err(e) => self.say(e),
        }
    }

    /// Replaces the config, remembering the old one for undo.
    fn edit(&mut self, next: Config) {
        if next == self.map.cfg {
            return;
        }
        let old = std::mem::replace(&mut self.map.cfg, next);
        self.undo.push(old);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.config_changed();
        if self.map.menu.open && self.map.menu.options {
            let now = self.map.options();
            self.map.menu.refresh(now);
        }
    }

    fn config_changed(&mut self) {
        self.map.apply_theme();
        self.map.resync();
        hook::set_alt_tab(self.map.cfg.alt_tab);
        keys::publish(self.hwnd, self.map.cfg.alt_tab, self.shell);
        if let Err(e) = store::save(&self.map.cfg) {
            self.say(e);
        }
        self.moving = true;
    }

    fn run(&mut self, c: Command) {
        let mut cfg = self.map.cfg.clone();
        let task = |s: &Self, f: fn() -> Result<String, String>| s.map.assets.loader.task(move || Msg::Done(f()));
        match c {
            Command::Theme { id } => {
                (cfg.theme, cfg.accent) = (id, None);
                self.edit(cfg);
            }
            Command::Accent { hex } => {
                cfg.accent = Some(hex);
                self.edit(cfg);
            }
            Command::View { view } => {
                cfg.view = view;
                self.edit(cfg);
                self.map.cam.fly_home();
            }
            Command::Pin { pin } => {
                let name = pin.title.clone();
                let new = cfg.pin(pin);
                self.edit(cfg);
                self.say(if new { format!("Pinned {name}") } else { format!("{name} is already pinned") });
            }
            Command::Group { name } => {
                if !cfg.groups.contains(&name) {
                    cfg.groups.push(name);
                }
                self.edit(cfg);
            }
            Command::AltTab { on } => {
                cfg.alt_tab = on;
                self.edit(cfg);
                self.say(if on { "Alt+Tab opens the map" } else { "Alt+Tab is back to Windows" });
            }
            Command::AltTabStyle { style } => {
                cfg.alt_tab_style = style;
                self.edit(cfg);
                self.say(format!("Alt+Tab animation: {}", style.label()));
            }
            Command::WheelMode { mode } => {
                cfg.wheel_mode = mode;
                self.edit(cfg);
                self.say(format!("Scrolling: {}", mode.label()));
            }
            Command::Screenshot => {
                // Give the map time to get out of the picture.
                self.leave(self.came_from, true);
                if self.mode == Mode::Shown {
                    self.mode = Mode::Leaving { to: None };
                    self.moving = true;
                }
                self.screenshot(450, false);
            }
            Command::HoldToStay { on } => {
                cfg.hold_to_stay = on;
                self.edit(cfg);
                self.say(if on { "Holding Alt+Tab keeps the map open" } else { "Releasing Alt always switches" });
            }
            Command::Motion { preset } => {
                (cfg.motion, cfg.motion_speed) = (preset, 1.0);
                self.edit(cfg);
                self.say(format!("Motion: {}", preset.label()));
            }
            Command::MotionSpeed { by } => {
                cfg.motion_speed = tuned(cfg.motion_speed, by);
                let text = format!("Motion speed {:.0}%", cfg.motion_speed * 100.0);
                self.edit(cfg);
                self.say(text);
            }
            Command::WheelZoom { by } => {
                cfg.wheel_zoom = tuned(cfg.wheel_zoom, by);
                let text = format!("Wheel zoom {:.0}%", cfg.wheel_zoom * 100.0);
                self.edit(cfg);
                self.say(text);
            }
            Command::Dock { dock } => {
                let text = format!("{} now lives on the {}", dock.title, dock.side.label());
                match cfg.dock(dock) {
                    Ok(()) => {
                        self.edit(cfg);
                        self.map.cam.fly_home();
                        self.say(text);
                    }
                    Err(e) => self.say(e),
                }
            }
            Command::Undock { command } => {
                cfg.docks.retain(|d| d.command != command);
                self.edit(cfg);
                self.say("Removed. Ctrl+Z to undo");
            }
            Command::ResetBlocks => {
                if cfg.placed.remove(cfg.view.label()).is_none() {
                    return self.say("Nothing has been moved in this layout");
                }
                self.edit(cfg);
                self.say("Blocks are back in place. Ctrl+Z to undo");
            }
            Command::Wallpaper { path } => {
                self.say(if path.is_some() { "Wallpaper set" } else { "Wallpaper removed" });
                cfg.wallpaper = path;
                self.edit(cfg);
            }
            Command::WallpaperDim { by } => {
                cfg.wallpaper_dim = (cfg.wallpaper_dim + by).clamp(0.0, 0.9);
                self.edit(cfg);
            }
            Command::AdminWindows { on } => {
                self.map.assets.loader.task(move || Msg::AdminWindows(on, keys::set_up(on)));
            }
            Command::PowerPlan { plan } => {
                self.map.assets.loader.task(move || Msg::Done(settings::power_plan(plan)));
            }
            Command::DarkMode { on } => self.map.assets.loader.task(move || Msg::Done(settings::dark_mode(on))),
            Command::GameMode { on } => self.map.assets.loader.task(move || Msg::Done(settings::game_mode(on))),
            Command::Undo | Command::Redo => {
                let undo = c == Command::Undo;
                let (from, to) = if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
                match from.pop() {
                    Some(prev) => {
                        to.push(std::mem::replace(&mut self.map.cfg, prev));
                        self.config_changed();
                        self.say(if undo { "Undone" } else { "Redone" });
                    }
                    None => self.say(if undo { "Nothing to undo" } else { "Nothing to redo" }),
                }
            }
            Command::Rescan => {
                self.map.rescan();
                self.say("Rescanning apps and games");
            }
            Command::PowerToys => {
                if let Err(e) = shell::powertoys() {
                    self.say(e);
                }
            }
            Command::Lock => task(self, settings::lock),
            Command::Sleep => task(self, settings::sleep),
            Command::Restart => task(self, || settings::shut_down(true)),
            Command::ShutDown => task(self, || settings::shut_down(false)),
            Command::Quit => self.quit = true,
        }
    }
}

/// Notes in the log where the map is stuck. As the shell it then ends itself, so that the
/// watchdog starts a fresh one.
fn watch_for_hangs(shell: bool) {
    let every = std::time::Duration::from_millis(500);
    std::thread::spawn(move || {
        let mut stall = Stall::default();
        loop {
            std::thread::sleep(every);
            let busy = BUSY.load(Relaxed);
            match stall.sample(busy, TURNS.load(Relaxed)) {
                // Three seconds within a single turn of the main loop.
                6 => {
                    store::log(&format!("the map is stuck handling message {busy:#x}"));
                    if let Ok(exe) = std::env::current_exe() {
                        let me = std::process::id().to_string();
                        let _ = std::process::Command::new(exe).args(["--stack", &me]).status();
                    }
                }
                14.. if shell => unsafe {
                    store::log("the map stayed stuck and is started again");
                    let _ = TerminateProcess(GetCurrentProcess(), 2);
                },
                _ => {}
            }
        }
    });
}

/// Counts for how many looks in a row the main loop has been busy with the same turn. Being
/// busy at every look is normal: that is what a long animation looks like.
#[derive(Default)]
struct Stall {
    turn: u32,
    looks: u32,
}

impl Stall {
    fn sample(&mut self, busy: u32, turn: u32) -> u32 {
        self.looks = if busy != 0 && turn == self.turn { self.looks + 1 } else { 0 };
        self.turn = turn;
        self.looks
    }
}

/// A multiplier after one more step, within its limits. Lands on exactly 1 on the way.
fn tuned(now: f64, by: f64) -> f64 {
    let v = (now * by).clamp(MIN_TUNE, MAX_TUNE);
    if (v - 1.0).abs() < 0.03 { 1.0 } else { v }
}

fn clipboard_text() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            let p = GlobalLock(h) as *const u16;
            let s = (!p.is_null()).then(|| PCWSTR(p).to_string().unwrap_or_default());
            let _ = GlobalUnlock(h);
            s
        });
        let _ = CloseClipboard();
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_animation_is_not_a_freeze() {
        let mut s = Stall::default();
        assert!((1..100).all(|turn| s.sample(1, turn) == 0));
        // Waiting for input takes as long as it takes.
        assert!((0..100).all(|_| s.sample(0, 99) == 0));
        assert_eq!((0..6).map(|_| s.sample(1, 99)).last(), Some(6));
        assert_eq!(s.sample(1, 100), 0);
    }
}
