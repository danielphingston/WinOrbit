//! The window classes, the window procedure and creating both windows.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::touch;
use super::CLASS;
use crate::data::loader::WM_DATA;
use crate::sys::hook::{WM_ALTTAB, WM_OVERVIEW};
use crate::sys::pad::WM_PAD;
use crate::sys::tray::{taskbar_message, WM_TASKBAR, WM_TRAY};

const HUD_CLASS: PCWSTR = w!("WinOrbitHud");

thread_local! {
    /// Messages wait here so that no window procedure ever re-enters the host.
    pub(super) static QUEUE: RefCell<VecDeque<(u32, WPARAM, LPARAM)>> = const { RefCell::new(VecDeque::new()) };
}

pub(super) static LEAVING: AtomicBool = AtomicBool::new(false);
/// Handle of the pointer to show over the map.
pub(super) static POINTER: AtomicIsize = AtomicIsize::new(0);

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
        touch::WM_POINTERACTIVATE if LEAVING.load(Relaxed) => return LRESULT(crate::sys::touch::PA_NOACTIVATE),
        // Alt must not start the invisible system menu.
        WM_SYSCOMMAND if w.0 & 0xFFF0 == SC_KEYMENU as usize => return LRESULT(0),
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP | WM_MOUSEWHEEL
        | WM_CAPTURECHANGED
        | WM_KEYDOWN | WM_CHAR | WM_HOTKEY | WM_CLOSE | WM_DROPFILES | WM_ALTTAB..=WM_OVERVIEW | WM_DATA | WM_TRAY | WM_PAD => {
            queue();
            return LRESULT(0);
        }
        touch::WM_POINTERDOWN | touch::WM_POINTERUPDATE | touch::WM_POINTERUP | touch::WM_POINTERCAPTURECHANGED
            if touch::is_touch_pointer(w) =>
        {
            queue();
            return LRESULT(0);
        }
        WM_ACTIVATE | WM_DISPLAYCHANGE => queue(),
        WM_SETTINGCHANGE if w.0 == SPI_SETDESKWALLPAPER.0 as usize => queue(),
        _ if m == taskbar_message() => QUEUE.with_borrow_mut(|q| q.push_back((WM_TASKBAR, w, l))),
        _ if m == crate::sys::bars::workspace_message() => crate::sys::bars::wake(),
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

pub(super) fn create_windows() -> windows::core::Result<(HWND, HWND)> {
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
        crate::sys::touch::quiet(hwnd);
        // Windows mutes notifications while a window covers the whole monitor, as a game does. This
        // mark says that ours are no such windows. One without it is enough to mute them.
        for h in [hwnd, hud] {
            let _ = SetPropW(h, w!("NonRudeHWND"), HANDLE(1 as _));
        }
        Ok((hwnd, hud))
    }
}
