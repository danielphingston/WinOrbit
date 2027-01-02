//! The window manager at work: takes keys and reports, asks the model, and makes the screen look like its answer.
mod apply;
mod commands;
mod desktop;
mod follow;
mod games;
mod menu;
mod settle;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::process::Child;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use orbit_wm::core::command::parse_line;
use orbit_wm::core::config::{Config, MAIN_MODE};
use orbit_wm::core::flight::Scene;
use orbit_wm::core::geom::Rect;
use orbit_wm::core::model::Model;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::sys::cloak::Cloak;
use desktop::Desk;
use crate::sys::dock::{Dock, WM_SPACE};
use crate::sys::events::{self, Event};
use crate::sys::flight::Flights;
use crate::sys::frames::Frames;
use crate::sys::hook::{self, WM_KEY};
use crate::sys::icons::IconTiles;
use crate::sys::popup::WM_MENU;
use crate::sys::strips::{Strips, WM_TAB};
use crate::sys::{from_wide, restore, screens, shell, wide};

/// Looks for new and closed windows, shortly after the last report: a program that opens causes many.
const LOOK: usize = 1;
/// Whether the windows went where they were sent.
const SETTLE: usize = 2;
/// Maximising is not reported.
const TICK: usize = 3;
/// The screens, or the bars on them, have changed.
const SCREENS: usize = 4;

pub use menu::CHOSEN;

/// The file with the workspaces that programs were on last.
const LAST: &str = "wm-last.txt";

pub struct App {
    window: HWND,
    model: Model,
    config: Config,
    mode: String,
    kept: restore::Kept,
    /// The windows of other workspaces that we have hidden.
    hidden: HashSet<Win>,
    /// Subset of `hidden` temporarily uncloaked at `HWND_BOTTOM` while a screen-sharing app is in front.
    exposed: HashSet<Win>,
    /// Where each window was last sent. It is sent again only when that changes, so that one that refuses is not fought.
    sent: HashMap<Win, Rect>,
    /// All that are open, also those that are minimised.
    met: HashSet<Win>,
    /// What is in the file with the workspaces that programs were on last.
    noted: String,
    marks: HashMap<Win, String>,
    /// The titles of tabs, as noted on their windows.
    labels: HashMap<Win, (Rect, bool)>,
    /// Tiles that are not as large as their place. Their border goes around what there is.
    odd: HashSet<Win>,
    /// Where each tile was when we last looked.
    seen: HashMap<Win, Rect>,
    /// Tiles of another size than they should have that were sent once more: to where, and how large they were.
    pushed: HashMap<Win, (Rect, Rect)>,
    /// Without their title bars.
    bare: HashSet<Win>,
    /// Maximised by the user or over the whole screen by itself: left alone until it no longer is.
    zoomed: HashSet<Win>,
    cloak: Cloak,
    frames: Frames,
    strips: Strips,
    icons: IconTiles,
    flights: Flights,
    /// What was on the screen last.
    scene: Option<Scene>,
    dock: Dock,
    guard: Option<Child>,
    /// The window in the user's hand, and where it was.
    held: Option<(Win, Rect)>,
    /// When the window with the focus went away.
    lost_focus: Option<Instant>,
    /// Previous foreground window we just cloaked during a workspace switch (ignore stale `Event::Front` bounce-backs).
    just_hid: Option<(Win, Instant)>,
    /// The user is on another of Windows' virtual desktops.
    away: bool,
    /// Or on the desktop, with everything minimised. Then `away` is set as well.
    desk: Desk,
    /// `tiling off`
    paused: bool,
    /// A game fills the screen, and has the mouse to itself.
    in_game: bool,
    /// It should fill the screen and did not, and for how many consecutive ticks.
    less: Option<(Win, u8)>,
    /// When each window came, and whether it has ever filled the screen by itself.
    came: HashMap<Win, (Instant, bool)>,
    retries: u8,
    /// Bounded waits for hung windows in `settle`.
    settle_waits: u8,
    /// How often `tick` has tried to bring a window back.
    uncloak_tries: HashMap<Win, u32>,
    /// `LOOK` is on its way.
    soon: bool,
    /// Fast `SPI_SETWORKAREA` timer is pending and must not be slowed down by unrelated `WM_SETTINGCHANGE`.
    fast_screens: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the app. None while the app is in the middle of something, or not there.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn event(what: Event, w: Win) {
    if with(|a| a.event(what, w)).is_none() {
        let window = unsafe { FindWindowW(wide(crate::CLASS).as_ptr(), null()) };
        if !window.is_null() {
            unsafe { SetTimer(window, LOOK, 30, None) };
        }
    }
}

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_KEY => {
                with(|a| a.key(wp));
                hook::answered();
            }
            WM_MENU => menu::open(w),
            WM_TAB => _ = with(|a| a.picked(wp as Win)),
            WM_SPACE => _ = with(|a| a.space_picked(wp)),
            WM_TIMER => {
                if wp != TICK {
                    KillTimer(w, wp);
                }
                with(|a| match wp {
                    LOOK => a.look(false),
                    SETTLE => a.settle(),
                    TICK => a.tick(),
                    SCREENS => {
                        a.fast_screens = false;
                        a.screens();
                    }
                    _ => {}
                });
            }
            WM_DISPLAYCHANGE => _ = SetTimer(w, SCREENS, 500, None),
            WM_SETTINGCHANGE => {
                if wp == SPI_SETWORKAREA as usize {
                    with(|a| a.fast_screens = true);
                    SetTimer(w, SCREENS, 16, None);
                } else if with(|a| !a.fast_screens).unwrap_or(true) {
                    SetTimer(w, SCREENS, 500, None);
                }
            }
            WM_COPYDATA => {
                if l == 0 {
                    return 0;
                }
                let d = &*(l as *const COPYDATASTRUCT);
                const MAX_IPC: u32 = 16 * 1024;
                if d.dwData != shell::LINE || d.lpData.is_null() || d.cbData == 0 || d.cbData > MAX_IPC || !d.cbData.is_multiple_of(2) {
                    return 0;
                }
                // Copy via byte slice to avoid unaligned `*const u16` UB.
                let bytes = std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize);
                let wide_buf: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
                let text = from_wide(&wide_buf);
                let Ok(run) = parse_line(&text) else { return 0 };
                if shell::starts_programs(&run) {
                    crate::log("another program wanted to start one through us: refused");
                    return 0;
                }
                return with(|a| a.run(&run)).is_some() as LRESULT;
            }
            WM_CLOSE => _ = DestroyWindow(w),
            WM_ENDSESSION if wp != 0 => _ = with(App::end),
            WM_DESTROY => {
                with(App::end);
                events::stop();
                hook::stop();
                crate::sys::notes::cleanup();
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(w, m, wp, l),
        }
        0
    }
}

pub fn run() -> Result<(), String> {
    let config = crate::read_config();
    let mut cloak = Cloak::new();
    restore::from_file(&mut cloak); // a copy that was killed together with its guard
    let window = unsafe {
        let (name, hi) = (wide(crate::CLASS), GetModuleHandleW(null()));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: name.as_ptr(), ..std::mem::zeroed() });
        // never shown, but not a message-only one: those are not told of changed screens
        CreateWindowExW(WS_EX_TOOLWINDOW, name.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), hi, null())
    };
    if window.is_null() {
        return Err("no window for messages".into());
    }
    let mut app = App {
        window,
        model: Model::default(),
        config: Config::default(),
        mode: MAIN_MODE.into(),
        kept: HashMap::new(),
        hidden: HashSet::new(),
        exposed: HashSet::new(),
        sent: HashMap::new(),
        met: HashSet::new(),
        noted: std::fs::read_to_string(crate::folder().join(LAST)).unwrap_or_default(),
        marks: HashMap::new(),
        labels: HashMap::new(),
        pushed: HashMap::new(),
        odd: HashSet::new(),
        seen: HashMap::new(),
        bare: HashSet::new(),
        zoomed: HashSet::new(),
        cloak,
        frames: Frames::new(),
        strips: Strips::new(),
        icons: IconTiles::new(),
        flights: Flights::new(),
        scene: None,
        dock: Dock::default(),
        guard: None,
        held: None,
        lost_focus: None,
        just_hid: None,
        away: false,
        desk: Desk::No,
        paused: false,
        in_game: false,
        less: None,
        came: HashMap::new(),
        retries: 0,
        settle_waits: 0,
        uncloak_tries: HashMap::new(),
        soon: false,
        fast_screens: false,
    };
    app.model.set_monitors(screens::all());
    if app.model.monitors.is_empty() {
        return Err("no screen".into());
    }
    if !restore::guarded(&mut app.guard) {
        return Err("the guard that gives windows back could not start".into());
    }
    app.model.read_notes(&app.noted);
    app.configure(config, true);
    app.look(true);
    APP.with(|a| *a.borrow_mut() = Some(app));
    events::listen();
    hook::install(window);
    unsafe {
        SetTimer(window, TICK, 500, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
    // now: once the thread is ending, neither Explorer nor our own windows can be talked to any more
    let app = APP.with(|a| a.borrow_mut().take());
    drop(app);
    Ok(())
}
