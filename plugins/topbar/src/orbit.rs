//! WinOrbit (`plugins/winorbit`), the map of the session. While it runs it has Alt+Tab, unless that is turned off in its own
//! options, and a Win key set to open it only has to tell the running map.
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

unsafe fn tell(msg: u32) -> bool {
    let Some(h) = map() else { return false };
    AllowSetForegroundWindow(u32::MAX); // the bar got the press, the map has to come to the front
    PostMessageW(h, msg, 0, 0) != 0
}

/// Win+Tab without Explorer. False: the bar's own window grid opens.
pub(crate) unsafe fn overview() -> bool {
    has_alt_tab() && tell(OVERVIEW)
}

/// `exe` is the program chosen for Start and the Win key. True when it is WinOrbit and runs: no second copy has to start.
pub(crate) unsafe fn toggle(exe: &str) -> bool {
    is_ours(exe) && tell(OPEN_OR_CLOSE)
}

fn is_ours(exe: &str) -> bool {
    exe.rsplit(['\\', '/']).next().is_some_and(|n| n.eq_ignore_ascii_case("winorbit.exe"))
}

#[test]
fn only_winorbit_is_told_instead_of_started() {
    assert!(is_ours(r"C:\Program Files\winorbit\WinOrbit.exe"));
    assert!(!is_ours(r"C:\winorbit\StartMenu.exe") && !is_ours(r"C:\orbital-watchdog.exe"));
}
