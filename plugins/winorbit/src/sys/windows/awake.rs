//! Keeps covered windows drawing while the map shows them.
//!
//! Browsers and the many apps built on them stop drawing once other windows cover them, so
//! behind a maximised window their previews stand still. They do not count a window above
//! them that is marked see-through (`WS_EX_TRANSPARENT`). So while the map is open every
//! window carries that mark, which changes nothing about how it looks or behaves under the
//! map. Windows of administrator programs cannot be marked.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::h;

/// Set on a window as long as the mark is ours, so that a later start can take back what a
/// crash left behind.
const OURS: PCWSTR = w!("WinOrbitSeeThrough");

/// A quick Alt+Tab is over before this and leaves the windows alone.
const SETTLED: Duration = Duration::from_millis(300);

pub struct Awake {
    /// The windows last asked for.
    asked: Vec<isize>,
    tx: Option<Sender<Vec<isize>>>,
    done: Receiver<()>,
}

impl Awake {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        let (end, done) = channel();
        // Its own thread: changing a window waits for the program it belongs to.
        std::thread::spawn(move || {
            serve(rx);
            let _ = end.send(());
        });
        Self { asked: vec![], tx: Some(tx), done }
    }

    /// Exactly these windows are to keep drawing.
    pub fn keep(&mut self, wins: impl Iterator<Item = isize> + Clone) {
        if wins.clone().eq(self.asked.iter().copied()) {
            return;
        }
        self.asked = wins.collect();
        if let Some(tx) = &self.tx {
            let _ = tx.send(self.asked.clone());
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.tx = None;
        let _ = self.done.recv_timeout(Duration::from_secs(1));
    }
}

fn serve(rx: Receiver<Vec<isize>>) {
    unsafe {
        let _ = EnumWindows(Some(tidy), LPARAM(0));
    }
    let mut marked: Vec<isize> = vec![];
    while let Ok(mut want) = rx.recv() {
        while !want.is_empty() {
            let Ok(newer) = rx.recv_timeout(SETTLED) else { break };
            want = newer;
        }
        let before = marked.clone();
        marked.retain(|w| want.contains(w) || !unmark(h(*w)));
        for w in want.iter().filter(|w| !before.contains(w)) {
            if mark(h(*w)) {
                marked.push(*w);
            }
        }
    }
    for w in marked {
        unmark(h(w));
    }
}

unsafe extern "system" fn tidy(h: HWND, _: LPARAM) -> BOOL {
    if !GetPropW(h, OURS).is_invalid() {
        unmark(h);
    }
    TRUE
}

/// False if the window has the mark by itself, is fullscreen, does not answer or may not be changed.
fn mark(h: HWND) -> bool {
    unsafe {
        if super::is_fullscreen_window(h) {
            return false; // never mutate GWL_EXSTYLE on a fullscreen game: it breaks DirectFlip / MPO
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        if ex & WS_EX_TRANSPARENT.0 as i32 != 0 || IsHungAppWindow(h).as_bool() || SetPropW(h, OURS, HANDLE(1 as _)).is_err() {
            return false;
        }
        SetLastError(ERROR_SUCCESS);
        if SetWindowLongW(h, GWL_EXSTYLE, ex | WS_EX_TRANSPARENT.0 as i32) == 0 && GetLastError() != ERROR_SUCCESS {
            let _ = RemovePropW(h, OURS);
            return false;
        }
        announce(h);
    }
    true
}

/// False if the program does not answer: to be tried again.
fn unmark(h: HWND) -> bool {
    unsafe {
        if IsHungAppWindow(h).as_bool() {
            return false;
        }
        SetWindowLongW(h, GWL_EXSTYLE, GetWindowLongW(h, GWL_EXSTYLE) & !(WS_EX_TRANSPARENT.0 as i32));
        let _ = RemovePropW(h, OURS);
        announce(h);
    }
    true
}

/// Browsers do not see the mark change by itself, but look again at what covers them whenever
/// an app's window has moved. They pass over the map, a popup, when it comes to the front.
unsafe fn announce(h: HWND) {
    NotifyWinEvent(EVENT_OBJECT_LOCATIONCHANGE, h, OBJID_WINDOW.0, CHILDID_SELF as i32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_gets_its_own_style_back() {
        unsafe {
            let new = |ex| CreateWindowExW(ex, w!("Static"), w!("awake"), WS_POPUP, 0, 0, 9, 9, None, None, None, None).unwrap();
            let style = |h| WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
            let plain = new(WS_EX_TOOLWINDOW);
            let before = style(plain);
            assert!(mark(plain) && style(plain) == before | WS_EX_TRANSPARENT);
            // What a crash leaves behind is found by its property.
            let _ = tidy(plain, LPARAM(0));
            assert_eq!(style(plain), before);
            assert!(GetPropW(plain, OURS).is_invalid());
            // One that is see-through by itself stays so.
            let own = new(WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT);
            assert!(!mark(own));
            let _ = tidy(own, LPARAM(0));
            assert!(style(own).contains(WS_EX_TRANSPARENT));
            for h in [plain, own] {
                let _ = DestroyWindow(h);
            }
        }
    }
}
