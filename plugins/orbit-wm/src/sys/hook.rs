//! The keyboard hook, on its own thread so that nothing we do can delay typing. It only compares keys and posts messages.
use std::ptr::{null, null_mut};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};

use orbit_wm::core::keys::{ALT, CTRL, SHIFT, WIN, mouse};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::focus::{VK_NOP, nudge};
use super::{wheel, wide};

/// wParam: the `id` of the [`Key`].
pub const WM_KEY: u32 = WM_APP + 1;

#[derive(Clone, Copy)]
pub struct Key {
    pub mods: u8,
    pub vk: u16,
    pub id: usize,
    /// Holding it down goes on and on.
    pub repeats: bool,
}

static KEYS: RwLock<Vec<Key>> = RwLock::new(Vec::new());
static TARGET: AtomicIsize = AtomicIsize::new(0);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// Keys whose press we took: their release is ours too.
static TAKEN: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];
/// When the oldest key was posted that has not been dealt with, 0 for none.
static WAITING: AtomicU32 = AtomicU32::new(0);

/// The name under which a shortcut is noted on our window, for WinRust's bar to let it pass. As in its `orbit_wm.rs`.
fn claim(k: &Key) -> Vec<u16> {
    wide(&format!("OrbitWm.{}.{}", k.mods, k.vk))
}

/// The shortcuts from now on.
pub fn set(window: HWND, keys: Vec<Key>) {
    let old = {
        let mut now = KEYS.write().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *now, keys.clone())
    };
    unsafe {
        old.iter().for_each(|k| _ = RemovePropW(window, claim(k).as_ptr()));
        keys.iter().for_each(|k| _ = SetPropW(window, claim(k).as_ptr(), (k.id + 1) as _));
    }
}

pub fn answered() {
    WAITING.store(0, Relaxed);
}

/// Should the window manager hang, the keys go back to Windows.
fn hangs() -> bool {
    let t = WAITING.load(Relaxed);
    t != 0 && unsafe { GetTickCount() }.wrapping_sub(t) > 1500
}

pub fn install(target: HWND) {
    TARGET.store(target as isize, Relaxed);
    std::thread::spawn(|| unsafe {
        THREAD_ID.store(GetCurrentThreadId(), Relaxed);
        let set = || SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), GetModuleHandleW(null()), 0);
        let mut hook = set();
        if hook.is_null() {
            crate::log("the keyboard hook could not be set");
        }
        // Windows takes a hook away without a word when it was once too slow, as after sleep
        let timer = SetTimer(null_mut(), 0, 60_000, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if m.message == WM_TIMER {
                if mods() == 0 {
                    wheel::release(); // let go of while the PC was locked
                }
                if !hook.is_null() {
                    UnhookWindowsHookEx(hook);
                }
                hook = set();
                if hook.is_null() {
                    crate::log("the keyboard hook could not be renewed");
                }
            }
        }
        if timer != 0 {
            KillTimer(null_mut(), timer);
        }
        wheel::release();
        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        THREAD_ID.store(0, Relaxed);
    });
}

/// Stops the hook thread cleanly so hooks and timers are released.
pub fn stop() {
    let tid = THREAD_ID.load(Relaxed);
    if tid != 0 {
        unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) };
    }
}

unsafe extern "system" fn proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && handle(matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN), &*(l as *const KBDLLHOOKSTRUCT)) {
            return 1;
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
}

pub(super) fn mods() -> u8 {
    let held = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } < 0;
    let ctrl = held(VK_LCONTROL) || held(VK_RCONTROL);
    // AltGr arrives as left Ctrl and right Alt: it types characters
    let alt_gr = held(VK_RMENU) && held(VK_LCONTROL);
    let bit = |on: bool, b: u8| if on { b } else { 0 };
    bit(held(VK_LWIN) || held(VK_RWIN), WIN)
        | bit(held(VK_LSHIFT) || held(VK_RSHIFT), SHIFT)
        | bit(ctrl && !alt_gr, CTRL)
        | bit(held(VK_LMENU) || (held(VK_RMENU) && !alt_gr), ALT)
}

fn post(id: usize) {
    unsafe {
        let now = GetTickCount().max(1);
        let _ = WAITING.compare_exchange(0, now, Relaxed, Relaxed);
        PostMessageW(TARGET.load(Relaxed) as HWND, WM_KEY, id, 0);
    }
}

fn bit_of(vk: u16) -> u8 {
    match vk {
        VK_LWIN | VK_RWIN => WIN,
        VK_LSHIFT | VK_RSHIFT => SHIFT,
        VK_LCONTROL | VK_RCONTROL => CTRL,
        _ => ALT,
    }
}

/// The wheel or a button of the mouse, which have shortcuts like a key. True if it is one.
pub(super) fn turned(vk: u16, whole: bool) -> bool {
    let Ok(keys) = KEYS.try_read() else { return false };
    let Some(key) = keys.iter().find(|k| k.vk == vk && k.mods == mods()).filter(|_| !hangs()) else { return false };
    if whole {
        post(key.id);
    }
    true
}

/// True to keep the key from everyone else.
fn handle(down: bool, k: &KBDLLHOOKSTRUCT) -> bool {
    let Ok(vk) = u16::try_from(k.vkCode) else { return false };
    if matches!(vk, VK_LWIN | VK_RWIN | VK_LMENU | VK_RMENU | VK_LCONTROL | VK_RCONTROL | VK_LSHIFT | VK_RSHIFT) {
        let bit = bit_of(vk);
        if let Ok(keys) = KEYS.try_read() {
            if !down {
                let left = mods() & !bit;
                let still = left != 0 && keys.iter().any(|k| mouse(k.vk) && k.mods & left != 0);
                if !still {
                    wheel::release();
                }
            } else if keys.iter().any(|k| mouse(k.vk) && k.mods & bit != 0) {
                wheel::listen();
            }
        } else if !down {
            wheel::release();
        }
    }
    let Some(taken) = TAKEN.get(vk as usize) else { return false };
    if vk == VK_NOP {
        return false;
    }
    if !down {
        return taken.swap(false, Relaxed);
    }
    let Ok(keys) = KEYS.try_read() else { return false };
    // most keys end here, before anything is asked of Windows
    if !keys.iter().any(|k| k.vk == vk) || hangs() {
        return false;
    }
    let mods = mods();
    let Some(key) = keys.iter().find(|k| k.vk == vk && k.mods == mods) else { return false };
    let again = taken.swap(true, Relaxed);
    if again && !key.repeats {
        return true;
    }
    if !again && mods & (WIN | ALT) != 0 {
        // or letting go of Win or Alt would open Start or a menu. From here and not by a message to this thread: Windows asks
        // the hook about all keys that are waiting before it hands out messages, and that Win is up could be among them
        nudge();
    }
    post(key.id);
    true
}
