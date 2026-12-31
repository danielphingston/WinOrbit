//! Global low-level keyboard hook, on its own thread so a slow frame can never delay typing.
//!
//! The hook only recognises gestures and posts messages; all decisions are made by the app.
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::win_used;

/// wParam: +1 / -1 selection step.
pub const WM_ALTTAB: u32 = WM_APP + 1;
/// wParam: 1 = switch to the selection, 0 = cancelled.
pub const WM_ALTTAB_END: u32 = WM_APP + 2;
/// wParam: 1 = the Win key, which first goes home when the map shows something else.
pub const WM_TOGGLE: u32 = WM_APP + 3;
/// Win+Tab while Explorer, which owns Task View, is not running.
pub const WM_OVERVIEW: u32 = WM_APP + 4;

static TARGET: AtomicIsize = AtomicIsize::new(0);
static ALT_TAB: AtomicBool = AtomicBool::new(true);
static WIN: AtomicBool = AtomicBool::new(false);
static WIN_TAB: AtomicBool = AtomicBool::new(false);
/// An Alt+Tab session is in progress.
static SESSION: AtomicBool = AtomicBool::new(false);
static HAND_OVER: AtomicBool = AtomicBool::new(false);
static TAB_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_ALONE: AtomicBool = AtomicBool::new(false);
static OVERVIEW_HELD: AtomicBool = AtomicBool::new(false);
static TOGGLE_HELD: AtomicBool = AtomicBool::new(false);

/// Unassigned virtual key used as a harmless "some key was pressed".
const VK_NOP: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// The gestures the map wants; the others stay with Windows.
#[derive(Clone, Copy)]
pub struct Wanted {
    pub alt_tab: bool,
    /// Win pressed on its own.
    pub win: bool,
    pub win_tab: bool,
}

pub fn install(target: HWND, wanted: Wanted) {
    retarget(target, wanted);
    std::thread::Builder::new()
        .name("keyboard-hook".into())
        .spawn(|| unsafe {
            let set = || SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), None, 0).ok();
            let Some(mut hook) = set() else { return };
            // Windows silently drops low-level hooks after sleep or brief stalls: renew periodically.
            let timer = SetTimer(None, 0, 60_000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_TIMER {
                    if GetAsyncKeyState(VK_LWIN.0 as i32) >= 0 && GetAsyncKeyState(VK_RWIN.0 as i32) >= 0 {
                        win_used::stop();
                    }
                    if let Some(fresh) = set() {
                        let _ = UnhookWindowsHookEx(hook);
                        hook = fresh;
                    }
                }
            }
            if timer != 0 {
                let _ = KillTimer(None, timer);
            }
            win_used::stop();
            let _ = UnhookWindowsHookEx(hook);
        })
        .expect("spawn hook thread");
}

/// Points an installed hook at a new map window with its settings.
pub fn retarget(target: HWND, wanted: Wanted) {
    TARGET.store(target.0 as isize, Relaxed);
    ALT_TAB.store(wanted.alt_tab, Relaxed);
    WIN.store(wanted.win, Relaxed);
    WIN_TAB.store(wanted.win_tab, Relaxed);
}

/// For the elevated listener: the map is another process, which may not take the foreground
/// from an administrator window unless this one allows it.
pub fn hand_over_focus() {
    HAND_OVER.store(true, Relaxed);
}

/// Tick count of the oldest message the map has not picked up yet, 0 for none.
static WAITING: AtomicU32 = AtomicU32::new(0);

/// The map calls this whenever it has handled its messages.
pub fn answered() {
    WAITING.store(0, Relaxed);
}

/// Milliseconds the map has left a gesture unanswered.
pub fn unanswered() -> u32 {
    match WAITING.load(Relaxed) {
        0 => 0,
        t => unsafe { GetTickCount() }.wrapping_sub(t),
    }
}

fn post(msg: u32, w: isize) {
    unsafe {
        if !HAND_OVER.load(Relaxed) {
            let _ = WAITING.compare_exchange(0, GetTickCount().max(1), Relaxed, Relaxed);
        }
        if HAND_OVER.load(Relaxed) {
            const ANY: u32 = u32::MAX;
            let _ = AllowSetForegroundWindow(ANY);
        }
        let _ = PostMessageW(HWND(TARGET.load(Relaxed) as _), msg, WPARAM(w as usize), LPARAM(0));
    }
}

/// Win is held for something else, so that letting go of it opens neither the map nor Start.
pub(super) fn win_used() {
    if WIN_ALONE.swap(false, Relaxed) {
        nudge();
    }
}

/// Right away, also from inside a hook: a message to the hook's own thread would come after keys that are waiting already,
/// such as the release of Win. Injects a no-op key. It stops Windows from treating Alt/Win as pressed on its own (which
/// would open a menu) and gives this process the right to change the foreground window.
pub fn nudge() {
    send(&[(VK_NOP, KEYBD_EVENT_FLAGS(0)), (VK_NOP, KEYEVENTF_KEYUP)]);
}

/// Lets go of the Win key in place of the real release, which has to be swallowed: Windows
/// opens Start on a release that directly follows the press.
fn release_win(vk: VIRTUAL_KEY) -> bool {
    send(&[(VK_NOP, KEYBD_EVENT_FLAGS(0)), (VK_NOP, KEYEVENTF_KEYUP), (vk, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)])
}

fn send(keys: &[(VIRTUAL_KEY, KEYBD_EVENT_FLAGS)]) -> bool {
    let mut inputs = [INPUT::default(); 6];
    let n = keys.len().min(inputs.len());
    for (slot, &(vk, flags)) in inputs[..n].iter_mut().zip(keys) {
        *slot = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } },
        };
    }
    unsafe { SendInput(&inputs[..n], size_of::<INPUT>() as i32) as usize == n }
}

unsafe extern "system" fn proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && handle(w.0 as u32, &*(l.0 as *const KBDLLHOOKSTRUCT)) {
        return LRESULT(1);
    }
    CallNextHookEx(None, code, w, l)
}

/// Returns true to swallow the key.
fn handle(msg: u32, k: &KBDLLHOOKSTRUCT) -> bool {
    let vk = VIRTUAL_KEY(k.vkCode as u16);
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let alt = k.flags.contains(LLKHF_ALTDOWN);
    let held = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 };

    if vk == VK_NOP {
        // Ours or that of WinRust's bar, which then has dealt with this press.
        WIN_ALONE.store(false, Relaxed);
        return false;
    }
    // Should the map ever get stuck, the keys go back to Windows.
    if unanswered() > 1500 {
        SESSION.store(false, Relaxed);
        win_used::stop();
        return false;
    }
    if matches!(vk, VK_LWIN | VK_RWIN) {
        if down {
            let wanted = WIN.load(Relaxed);
            // While it is held the keyboard presses it again and again (or the other Win key is already down).
            if held(VK_LWIN) || held(VK_RWIN) {
                return wanted;
            }
            WIN_ALONE.store(wanted, Relaxed);
            if wanted {
                win_used::watch();
            }
            return false;
        }
        win_used::stop();
        if WIN_ALONE.swap(false, Relaxed) && release_win(vk) {
            post(WM_TOGGLE, 1);
            return true;
        }
    } else {
        WIN_ALONE.store(false, Relaxed);
        win_used::stop();
    }
    if vk == VK_TAB && WIN_TAB.load(Relaxed) && held(VK_LWIN) && !alt {
        if down && !OVERVIEW_HELD.swap(true, Relaxed) {
            post(WM_OVERVIEW, 0);
        } else if !down {
            OVERVIEW_HELD.store(false, Relaxed);
        }
        return true;
    }
    if SESSION.load(Relaxed) {
        // Recover if Alt release was lost to UAC, Win+L, or Ctrl+Alt+Del.
        if !alt && !held(VK_MENU) && !held(VK_LMENU) && !held(VK_RMENU) {
            SESSION.store(false, Relaxed);
            TAB_DOWN.store(false, Relaxed);
            post(WM_ALTTAB_END, 0);
        } else {
            let step = match vk {
                // Auto-repeat does not count, so holding both keys means "hold", not "spin".
                VK_TAB if down && TAB_DOWN.swap(true, Relaxed) => return true,
                VK_TAB => Some(if held(VK_SHIFT) { -1 } else { 1 }),
                VK_RIGHT | VK_DOWN => Some(1),
                VK_LEFT | VK_UP => Some(-1),
                _ => None,
            };
            match vk {
                _ if step.is_some() => {
                    if down {
                        post(WM_ALTTAB, step.unwrap_or(1));
                    } else if vk == VK_TAB {
                        TAB_DOWN.store(false, Relaxed);
                    }
                    return true;
                }
                VK_ESCAPE => {
                    if down {
                        SESSION.store(false, Relaxed);
                        post(WM_ALTTAB_END, 0);
                    }
                    return true;
                }
                VK_LMENU | VK_RMENU | VK_MENU if !down => {
                    SESSION.store(false, Relaxed);
                    post(WM_ALTTAB_END, 1);
                }
                _ => {}
            }
            return false;
        }
    }
    if down && alt && vk == VK_TAB && ALT_TAB.load(Relaxed) && !held(VK_CONTROL) {
        SESSION.store(true, Relaxed);
        TAB_DOWN.store(true, Relaxed);
        nudge();
        post(WM_ALTTAB, if held(VK_SHIFT) { -1 } else { 1 });
        return true;
    }
    if vk == VK_OEM_3 {
        if !down {
            return TOGGLE_HELD.swap(false, Relaxed);
        }
        if alt {
            // Auto-repeat must not open and close the map over and over.
            if !TOGGLE_HELD.swap(true, Relaxed) {
                nudge();
                post(WM_TOGGLE, 0);
            }
            return true;
        }
    }
    false
}

/// Presses the Windows key together with a letter.
pub fn win_plus(letter: u8, shift: bool) -> bool {
    let (down, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
    let key = VIRTUAL_KEY(letter as u16);
    let mut keys = vec![(VK_LWIN, down), (VK_LSHIFT, down), (key, down), (key, up), (VK_LSHIFT, up), (VK_LWIN, up)];
    keys.retain(|k| shift || k.0 != VK_LSHIFT);
    send(&keys)
}

/// Taps Space (e.g. to open the focused Windows system-tray overflow button after Win+B).
pub fn tap_space() -> bool {
    send(&[(VK_SPACE, KEYBD_EVENT_FLAGS(0)), (VK_SPACE, KEYEVENTF_KEYUP)])
}

/// Win+Alt+Space, the PowerToys Command Palette shortcut.
pub fn send_powertoys_hotkey() -> bool {
    let (down, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
    send(&[(VK_LWIN, down), (VK_LMENU, down), (VK_SPACE, down), (VK_SPACE, up), (VK_LMENU, up), (VK_LWIN, up)])
}
