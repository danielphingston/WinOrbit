//! Live DWM thumbnails.

use std::collections::HashMap;

use orbit_core::R;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;

use super::h;

/// Live previews composited by DWM on top of our window: no capture, no copies.
pub struct Thumbs {
    dest: HWND,
    live: HashMap<(isize, bool), Thumb>,
}

struct Thumb {
    id: isize,
    shown: Option<(RECT, u8)>,
}

pub struct ThumbReq {
    pub hwnd: isize,
    pub rect: R,
    pub alpha: f64,
    /// The second preview of a window, in its place beside home.
    pub dock: bool,
}

impl Thumbs {
    pub fn new(dest: HWND) -> Self {
        Self { dest, live: HashMap::new() }
    }

    /// Makes exactly `want` visible. Unchanged thumbnails are not touched.
    pub fn sync(&mut self, want: &[ThumbReq]) {
        for q in want {
            let t = self.live.entry((q.hwnd, q.dock)).or_insert_with(|| Thumb {
                id: unsafe { DwmRegisterThumbnail(self.dest, h(q.hwnd)) }.unwrap_or(0),
                shown: None,
            });
            let rc = RECT {
                left: q.rect.x.round() as i32,
                top: q.rect.y.round() as i32,
                right: q.rect.right().round() as i32,
                bottom: q.rect.bottom().round() as i32,
            };
            let state = Some((rc, (q.alpha.clamp(0.0, 1.0) * 255.0) as u8));
            if t.id != 0 && t.shown != state {
                t.shown = state;
                set(t.id, state);
            }
        }
        self.live.retain(|(hwnd, dock), t| {
            if want.iter().any(|q| q.hwnd == *hwnd && q.dock == *dock) {
                return true;
            }
            if t.shown.take().is_some() {
                set(t.id, None);
            }
            let alive = unsafe { IsWindow(h(*hwnd)).as_bool() };
            if !alive && t.id != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(t.id);
                }
            }
            alive
        });
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        for t in self.live.values().filter(|t| t.id != 0) {
            unsafe {
                let _ = DwmUnregisterThumbnail(t.id);
            }
        }
    }
}

fn set(id: isize, state: Option<(RECT, u8)>) {
    let mut p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE, fVisible: FALSE, ..Default::default() };
    if let Some((rc, opacity)) = state {
        p.dwFlags |= DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY;
        p.rcDestination = rc;
        p.opacity = opacity;
        p.fVisible = TRUE;
    }
    unsafe {
        let _ = DwmUpdateThumbnailProperties(id, &p);
    }
}
