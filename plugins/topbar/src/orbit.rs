//! WinOrbit (`plugins/winorbit`), the map of the session. While it runs it has Alt+Tab, unless that is turned off in its own
//! options, and it stands in for our Start unless another program is chosen for that. The bar itself stays off the screen
//! meanwhile (a setting): everything else it does goes on, and the map opens its panels.
//!
//! Its hook stands behind ours as soon as ours is set again (every 30 s, startup.rs), so ours has to let the keys through.

use super::*;
use std::sync::atomic::AtomicU64;
use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;

// As in WinOrbit's sys/hook.rs and sys/keys.rs.
const OPEN_OR_CLOSE: u32 = WM_APP + 3;
const OVERVIEW: u32 = WM_APP + 4;

/// Sent by the map: open a panel or a tool, or show and hide the bar (`asked`).
pub(crate) const ASK: u32 = WM_APP + 0x2F91; // far from the bar's own messages, which grow with every release

static BARLESS: AtomicBool = AtomicBool::new(false);
static UNTIL: AtomicU64 = AtomicU64::new(0); // the map may still be starting, or starting again

thread_local! {
    static TRAY_BUTTON: Cell<Option<POINT>> = const { Cell::new(None) }; // the middle of the map's button, at its top
    static TRAY_SHUT: Cell<u64> = const { Cell::new(0) }; // when the tray icons were last put away
}

/// No bar on the screen: the map takes its place. Without the map the bar is back within seconds.
pub(crate) fn barless() -> bool {
    BARLESS.load(Relaxed)
}

/// Explorer runs next to the map: Windows' own Snipping Tool gets its keys (Win+Shift+S, Win+Shift+R, PrtSc).
pub(crate) fn windows_keys() -> bool {
    barless() && EXPLORER_UP.load(Relaxed)
}

/// Windows Terminal's drop-down window gets Win+`, which is our "Previous desktop" otherwise.
pub(crate) fn lends_grave() -> bool {
    use winrust_common::shortcuts as sc;
    sc::cached(sc::Action::DesktopPrev) == sc::Action::DesktopPrev.default() && windows_keys()
}

unsafe fn look() -> bool {
    let now = now_ms();
    if map().is_some() { UNTIL.fetch_max(now + 3000, Relaxed); }
    let hide = opt(Opt::BarWithOrbit) == 0 && now < UNTIL.load(Relaxed);
    BARLESS.swap(hide, Relaxed) != hide
}

/// Before the bar first takes its place. At sign-in the map starts later than we do, and the bar must not flash by.
pub(crate) unsafe fn ready(hwnd: HWND) {
    ChangeWindowMessageFilterEx(hwnd, ASK, MSGFLT_ALLOW, null_mut()); // the bar may run elevated, the map does not
    let installed = std::env::var_os("ProgramFiles").is_some_and(|p| PathBuf::from(p).join(r"WinOrbit\winorbit.exe").is_file());
    if installed { UNTIL.store(now_ms() + 20_000, Relaxed); }
    look();
}

pub(crate) unsafe fn tick(hwnd: HWND) {
    if !look() { return; }
    if !barless() { appbar_new(hwnd); }
    place(hwnd);
    bar_anim(hwnd);
}

pub(crate) unsafe fn asked(hwnd: HWND, what: WPARAM, win: LPARAM) {
    match what {
        0 => fly::toggle(fly::Kind::Quick),
        1 => fly::toggle(fly::Kind::Cal),
        2 => tray(win),
        3 => settings::bar_settings(),
        4 => { PostMessageW(hwnd, SNIP, 6, 0); }
        5 => { PostMessageW(hwnd, SNIP, 0, 0); }
        // Windows does not let the map take the foreground from an administrator window: it stays behind, or the window
        // picked on it does. We may.
        6 => activate::bring(win as HWND),
        20 | 21 => {
            set_opt(Opt::BarWithOrbit, (what == 20) as u32);
            tick(hwnd);
        }
        _ => {}
    }
}

/// The tray icons, above the map's button for them. The press on that button already puts them away when they are open: the
/// map comes to the front with it.
unsafe fn tray(at: LPARAM) {
    if now_ms() - TRAY_SHUT.get() < 400 { return; }
    TRAY_BUTTON.set((at != 0).then_some(POINT { x: at as i16 as i32, y: (at >> 16) as i16 as i32 }));
    fly_toggle();
}

pub(crate) fn tray_shut() {
    TRAY_SHUT.set(unsafe { now_ms() });
}

/// Where the tray icons go while the bar, and with it their chevron, is not on the screen.
pub(crate) unsafe fn tray_pos(w: i32, h: i32) -> Option<(i32, i32)> {
    let at = TRAY_BUTTON.get().filter(|_| barless())?;
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
    GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut mi);
    let m = mi.rcMonitor;
    Some(above(at, (w, h), [m.left, m.top, m.right, m.bottom], sc(8)))
}

fn above(at: POINT, (w, h): (i32, i32), m: [i32; 4], gap: i32) -> (i32, i32) {
    ((at.x - w / 2).min(m[2] - w - gap).max(m[0] + gap), (at.y - h - gap).max(m[1] + gap))
}

unsafe fn map() -> Option<HWND> {
    let h = FindWindowW(wide("WinOrbitMap").as_ptr(), null());
    (!h.is_null()).then_some(h)
}

/// The map wants Alt+Tab: it says so in a window property, 1 = yes.
pub(crate) unsafe fn has_alt_tab() -> bool {
    map().is_some_and(|h| GetPropW(h, wide("WinOrbitAltTab").as_ptr()) as usize == 1)
}

/// The map's Alt+Tab. Its Alt release passes too, as SWITCHING stays off; a switcher of ours already open by a swipe goes on.
pub(crate) unsafe fn takes(k: &KBDLLHOOKSTRUCT) -> bool {
    k.vkCode == VK_TAB as u32 && k.flags & LLKHF_ALTDOWN != 0 && !SWITCHING.load(Relaxed) && has_alt_tab()
}

unsafe fn tell(msg: u32, w: WPARAM) -> bool {
    let Some(h) = map() else { return false };
    AllowSetForegroundWindow(u32::MAX); // the bar got the press, the map has to come to the front
    PostMessageW(h, msg, w, 0) != 0
}

/// Win+Tab without Explorer. False: the bar's own window grid opens.
pub(crate) unsafe fn overview() -> bool {
    has_alt_tab() && tell(OVERVIEW, 0)
}

/// Start, the Win key and the search button: the map is all three, so while it runs our Start stays closed.
pub(crate) unsafe fn start() -> bool {
    if map().is_none() { return false; }
    fly::close();
    tell(OPEN_OR_CLOSE, 1) // 1: from elsewhere on the map it first goes home
}

pub(crate) fn is_ours(exe: &str) -> bool {
    exe.rsplit(['\\', '/']).next().is_some_and(|n| n.eq_ignore_ascii_case("winorbit.exe"))
}

#[test]
fn the_tray_opens_above_its_button_and_stays_on_the_monitor() {
    let m = [0, 0, 2560, 1440];
    assert_eq!(above(POINT { x: 1500, y: 1390 }, (200, 100), m, 8), (1400, 1282));
    assert_eq!(above(POINT { x: 2500, y: 1390 }, (200, 100), m, 8), (2352, 1282));
    assert_eq!(above(POINT { x: -1900, y: 40 }, (200, 100), [-1920, 0, 0, 1080], 8), (-1912, 8));
}

#[test]
fn only_winorbit_is_told_instead_of_started() {
    assert!(is_ours(r"C:\Program Files\winorbit\WinOrbit.exe"));
    assert!(!is_ours(r"C:\winorbit\StartMenu.exe") && !is_ours(r"C:\orbital-watchdog.exe"));
}
