//! WinOrbit (`plugins/winorbit`), the map of the session. While it runs it has Alt+Tab, unless that is turned off in its own
//! options, and it stands in for our Start unless another program is chosen for that.
//!
//! Its hook stands behind ours as soon as ours is set again (every 30 s, startup.rs), so ours has to let the keys through.

use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;

// As in WinOrbit's sys/hook.rs and sys/keys.rs.
const OPEN_OR_CLOSE: u32 = WM_APP + 3;
const OVERVIEW: u32 = WM_APP + 4;

unsafe fn map() -> Option<HWND> {
    let h = FindWindowW(wide("WinOrbitMap").as_ptr(), null());
    (!h.is_null()).then_some(h)
}

/// The map wants Alt+Tab: it says so in a window property, 1 = yes.
pub(crate) unsafe fn has_alt_tab() -> bool {
    map().is_some_and(|h| GetPropW(h, wide("WinOrbitAltTab").as_ptr()) as usize == 1)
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
fn only_winorbit_is_told_instead_of_started() {
    assert!(is_ours(r"C:\Program Files\winorbit\WinOrbit.exe"));
    assert!(!is_ours(r"C:\winorbit\StartMenu.exe") && !is_ours(r"C:\orbital-watchdog.exe"));
}
