//! The real window: modes, messages, Alt+Tab, and the hand-off between map and apps.
mod actions;
mod commands;
mod config;
mod hangs;
mod hot_edge;
mod item_menu;
mod keyboard;
mod main_loop;
mod message;
mod modes;
mod pad;
mod paper;
mod pictures;
mod pointer;
mod shell_keys;
mod sound;
mod split;
mod switching;
mod touch;
mod viewer;
mod visual;
mod wheel;
mod window;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::thread::Thread;
use std::time::{Duration, Instant};

use orbit_core::{Config, R, V2};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::DragAcceptFiles;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::data::listen::Listener;
use crate::data::loader::{Loader, Msg};
use crate::data::sound::{self as speaker, Ask};
use crate::data::telemetry;
use crate::store;
use crate::sys::gfx::{Gfx, Surface};
use crate::sys::hook::{self, WM_TOGGLE};
use crate::sys::priority::normal_after;
use crate::sys::tray::Tray;
use crate::sys::windows::{Awake, ThumbReq, Thumbs, WindowList};
use crate::sys::{bars, keys, settings, shellkeys, taskbar};
use crate::ui::map::Map;
use crate::ui::world::Thing;
use hot_edge::HotEdge;
use pad::Driver;
pub use paper::{follows, Paper};
use pointer::Press;
use switching::Switching;
use touch::Touch;

pub const CLASS: PCWSTR = w!("WinOrbitMap");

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

struct Host {
    hwnd: HWND,
    hud: HWND,
    g: Gfx,
    main: Surface,
    over: Surface,
    map: Map,
    listener: Listener,
    rx: Receiver<Msg>,
    thumbs: Thumbs,
    want: Vec<ThumbReq>,
    awake: Awake,
    /// Frames drawn so far.
    frames: u32,
    /// Pictures of minimised windows in the last frame that may turn out to be empty.
    unseen: Vec<(isize, R)>,
    list: WindowList,
    mode: Mode,
    shell: bool,
    visible: Arc<AtomicBool>,
    sampler: Thread,
    speaker: Sender<Ask>,
    tray: Option<Tray>,
    /// Monitor being covered, in virtual-screen pixels.
    mon: R,
    /// Window that was in front when the map was opened.
    came_from: Option<isize>,
    /// The window that was entered through its preview beside home: only then the way back leads there as well. From all others,
    /// as after Alt+Tab, it leads to the block with the windows.
    from_pin: Option<isize>,
    switching: Option<Switching>,
    last_toggle: Option<Instant>,
    /// Wheel movement not yet turned into a step, and when the last bit of it came.
    wheel: (f64, Instant),
    /// When the wheel last turned, and whether it scrolled text rather than zoomed.
    reading: (Instant, bool),
    /// The wheel had been still before it turned.
    fresh: bool,
    /// The user has been told how to zoom while the wheel scrolls.
    told: bool,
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
    touch: Touch,
    hot_edge: HotEdge,
    pad: Driver,
    /// First half of a typed character that comes in two.
    high_half: Option<u16>,
    mouse: V2,
    last_click: Option<(Thing, f64)>,
    /// Why the last change could not be saved, until it has been shown.
    save_error: Option<String>,
    undo: Vec<Config>,
    redo: Vec<Config>,
    dirty: bool,
    moving: bool,
    quit: bool,
    /// When apps and games were last looked for.
    scanned: Instant,
    /// When the program started.
    begun: Instant,
    /// Since when the map is hidden, until its pictures have been freed.
    hidden_since: Option<Instant>,
    last_frame: Instant,
    last_poll: Instant,
    /// Set after losing focus: when to look at who has it now.
    check_focus: Option<Instant>,
    /// Until when the map stays in front although other windows open. The first input ends it.
    arriving: Option<Instant>,
    /// The wallpaper when we last looked.
    paper: Option<Paper>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Start {
    Open,
    /// Waits for the Win key or Alt+Tab.
    Hidden,
    /// Opens if the options say so.
    SignIn,
}
const ARRIVAL: Duration = Duration::from_secs(60);
const ASFW_ANY: u32 = u32::MAX;

pub fn run(shell_mode: bool, start: Start) -> Result<(), String> {
    let err = |e: windows::core::Error| e.message();
    unsafe {
        // A second launch just opens the running map.
        if let Ok(h) = FindWindowW(CLASS, None) {
            if !h.is_invalid() {
                if start != Start::Open {
                    return Ok(());
                }
                hook::nudge();
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                return PostMessageW(h, WM_TOGGLE, WPARAM(0), LPARAM(0)).map_err(err);
            }
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    if start == Start::SignIn && !config::wanted_at_sign_in() {
        return Ok(());
    }
    normal_after(ARRIVAL);
    let mut host = Host::new(shell_mode).map_err(err)?;
    if start == Start::Hidden || (start == Start::SignIn && !host.map.cfg.open_at_sign_in) {
        host.visible.store(false, Relaxed); // nothing to measure for until it opens
    } else {
        host.arriving = (start == Start::SignIn).then(|| Instant::now() + ARRIVAL);
        host.summon(None);
    }
    host.main_loop();
    Ok(())
}

impl Host {
    fn new(shell_mode: bool) -> windows::core::Result<Host> {
        let (hwnd, hud) = window::create_windows()?;
        let g = Gfx::new()?;
        let (main, over) = (g.surface(hwnd, 64, 64)?, g.surface(hud, 64, 64)?);
        let (loader, rx) = Loader::new(hwnd);
        let visible = Arc::new(AtomicBool::new(true));
        let out = loader.out.clone();
        let sampler = telemetry::spawn(visible.clone(), move |t| out.send(Msg::Telemetry(t)));
        let speaker = speaker::spawn(loader.out.clone());
        let listener = Listener::new(loader.out.clone());
        let (cfg, note) = store::load();
        let wanted = config::wanted(&cfg, shell_mode);
        keys::publish(hwnd, wanted);
        hook::install(hwnd, wanted);
        let mut map = Map::new(cfg, store::themes(), loader, 64, 64, 1.0);
        if let Some(n) = note {
            map.say(n);
            let _ = store::save(&map.cfg);
        }
        unsafe { DragAcceptFiles(hwnd, true) };
        if keys::installed() {
            map.assets.loader.task(|| Msg::Done(keys::start().map(|_| String::new())));
        }
        if map.cfg.tiling {
            map.assets.loader.task(|| Msg::Done(crate::sys::tiling::set(true).map(|_| String::new())));
        }
        if shell_mode {
            settings::hide_minimized_stubs();
        }
        taskbar::hide(map.cfg.hide_taskbar && !shell_mode);
        crate::sys::tray_host::sync(map.cfg.hide_taskbar && !shell_mode && !crate::sys::winrust::running());
        bars::watch();
        crate::sys::pad::enable(map.cfg.controller);
        crate::sys::pad::watch(hwnd, visible.clone());
        hangs::watch_for_hangs(shell_mode);
        Ok(Host {
            hwnd,
            hud,
            g,
            main,
            over,
            map,
            listener,
            rx,
            thumbs: Thumbs::new(hwnd),
            want: vec![],
            awake: Awake::start(),
            frames: 0,
            unseen: vec![],
            list: WindowList::default(),
            mode: Mode::Hidden,
            shell: shell_mode,
            visible,
            sampler,
            speaker,
            tray: (!shell_mode).then(|| Tray::new(hwnd)),
            mon: R::default(),
            came_from: None,
            from_pin: None,
            switching: None,
            last_toggle: None,
            wheel: (0.0, Instant::now()),
            reading: (Instant::now(), false),
            fresh: true,
            told: false,
            settle: None,
            keys_left: if shell_mode { shellkeys::all() } else { vec![] },
            keys_retry: shell_mode.then(|| (Instant::now(), 0)),
            soft: false,
            fade: 0.0,
            hud_shown: None,
            press: None,
            touch: Touch::default(),
            hot_edge: HotEdge::default(),
            pad: Driver::default(),
            high_half: None,
            mouse: V2::default(),
            last_click: None,
            save_error: None,
            undo: vec![],
            redo: vec![],
            dirty: false,
            moving: false,
            quit: false,
            scanned: Instant::now(),
            begun: Instant::now(),
            hidden_since: None,
            last_frame: Instant::now(),
            last_poll: Instant::now(),
            check_focus: None,
            arriving: None,
            paper: None,
        })
    }
}
