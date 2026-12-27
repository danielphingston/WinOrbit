//! Hides the windows of other workspaces the way Windows hides those of other virtual desktops: they keep running and
//! drawing, and are not told. Only the shell may do that to windows of other programs, so Explorer is asked. The interface
//! is not documented and may change with any update of Windows: then windows are minimised instead.
use std::ffi::c_void;
use std::ptr::null_mut;
use std::time::Duration;

use orbit_wm::core::tree::Win;
use windows_sys::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::GUID;

use super::windows::{cloaked, h, minimised};

const IMMERSIVE_SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
const SERVICE_PROVIDER: GUID = GUID::from_u128(0x6d5140c1_7436_11ce_8034_00aa006009fa);
/// IApplicationViewCollection, newest first.
const VIEWS: [GUID; 2] = [
    GUID::from_u128(0x1841c6d7_4f9d_42c0_af41_8747538f10e5),
    GUID::from_u128(0x2c08adf0_a386_4b35_9250_0fe183476fcc),
];

type Object = *mut *const *const c_void;

/// Entry `n` of an object's table of functions.
unsafe fn method(o: Object, n: usize) -> *const c_void {
    unsafe { *(*o).add(n) }
}

unsafe fn release(o: Object) {
    type Release = unsafe extern "system" fn(Object) -> u32;
    unsafe { std::mem::transmute::<*const c_void, Release>(method(o, 2))(o) };
}

pub struct Cloak {
    /// Null after an Explorer without this interface.
    views: Object,
}

impl Cloak {
    /// Also starts COM on this thread. Multithreaded: otherwise a call to Explorer could run our own window messages
    /// while it waits, in the middle of a change.
    pub fn new() -> Self {
        unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32) };
        let mut c = Self { views: null_mut() };
        c.connect();
        c
    }

    /// Needed again after Explorer was restarted.
    fn connect(&mut self) {
        type QueryService = unsafe extern "system" fn(Object, *const GUID, *const GUID, *mut Object) -> i32;
        unsafe {
            if !self.views.is_null() {
                release(self.views);
                self.views = null_mut();
            }
            let mut provider: Object = null_mut();
            let got = CoCreateInstance(&IMMERSIVE_SHELL, null_mut(), CLSCTX_LOCAL_SERVER, &SERVICE_PROVIDER, &mut provider as *mut Object as _);
            if got < 0 || provider.is_null() {
                return;
            }
            let query: QueryService = std::mem::transmute(method(provider, 3));
            for id in &VIEWS {
                let mut found: Object = null_mut();
                if query(provider, id, id, &mut found) >= 0 && !found.is_null() {
                    self.views = found;
                    break;
                }
            }
            release(provider);
        }
    }

    fn set(&self, w: Win, on: bool) -> bool {
        type GetViewForHwnd = unsafe extern "system" fn(Object, *mut c_void, *mut Object) -> i32;
        type SetCloak = unsafe extern "system" fn(Object, u32, i32) -> i32;
        if self.views.is_null() {
            return false;
        }
        unsafe {
            let find: GetViewForHwnd = std::mem::transmute(method(self.views, 6));
            let mut view: Object = null_mut();
            if find(self.views, h(w) as _, &mut view) < 0 || view.is_null() {
                return false;
            }
            let set: SetCloak = std::mem::transmute(method(view, 12));
            let done = set(view, 1, if on { 2 } else { 0 }) >= 0;
            release(view);
            // what counts is what happened, as the table may have changed under us
            done && cloaked(w) == on
        }
    }

    pub fn hide(&mut self, w: Win) {
        if self.set(w, true) {
            return;
        }
        self.connect();
        if !self.set(w, true) {
            crate::log(&format!("could not cloak {w:#x}, minimised it"));
            unsafe { ShowWindowAsync(h(w), SW_SHOWMINNOACTIVE) };
        }
    }

    /// False if Windows did not do it. That passes, as was seen around a prompt for administrator rights: try again later.
    #[must_use]
    pub fn show(&mut self, w: Win) -> bool {
        if cloaked(w) && !self.set(w, false) {
            self.connect();
            if !self.set(w, false) {
                return false;
            }
        }
        if minimised(w) {
            unsafe { ShowWindowAsync(h(w), SW_SHOWNOACTIVATE) };
        }
        true
    }

    /// The last chance of windows that we let go of: tries for a second.
    pub fn show_now(&mut self, mut wins: Vec<Win>) {
        for _ in 0..20 {
            wins.retain(|&w| !self.show(w));
            if wins.is_empty() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        wins.iter().for_each(|w| crate::log(&format!("could not bring {w:#x} back")));
    }
}
