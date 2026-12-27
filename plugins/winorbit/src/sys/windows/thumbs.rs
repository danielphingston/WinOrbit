//! Live DWM thumbnails.

use std::collections::HashMap;

use orbit_core::R;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;

use super::h;

/// Live previews composited by DWM on top of our window: no capture, no copies.
pub struct Thumbs {
    dest: HWND,
    live: HashMap<(isize, bool), Thumb>,
    /// How many were registered so far.
    count: u64,
}

struct Thumb {
    id: isize,
    shown: Option<(RECT, u8)>,
    /// Windows draws those registered later over the others.
    nth: u64,
}

pub struct ThumbReq {
    pub hwnd: isize,
    pub rect: R,
    pub alpha: f64,
    /// The second preview of a window, in its place beside home.
    pub dock: bool,
    pub minimized: bool,
}

impl Thumbs {
    pub fn new(dest: HWND) -> Self {
        Self { dest, live: HashMap::new(), count: 0 }
    }

    /// True if syncing `want` will update any thumbnail's visibility, bounds, opacity or Z-order.
    pub fn needs_sync(&self, want: &[ThumbReq]) -> bool {
        for (i, q) in want.iter().enumerate() {
            let state = Some(thumb_state(q));
            let Some(t) = self.live.get(&(q.hwnd, q.dock)) else { return true };
            // not for one that Windows refuses: the caller would wait for the graphics card at every frame
            if t.id != 0 && t.shown != state {
                return true;
            }
            if want[..i].iter().any(|o| o.rect.intersects(&q.rect) && self.live.get(&(o.hwnd, o.dock)).is_some_and(|ot| ot.nth > t.nth)) {
                return true;
            }
        }
        self.live.iter().any(|(&(hwnd, dock), t)| {
            t.shown.is_some() && !want.iter().any(|q| q.hwnd == hwnd && q.dock == dock)
        })
    }

    /// Unregisters all DWM thumbnails (used when hidden for a long time or while gaming).
    pub fn clear(&mut self) {
        for (_, mut t) in self.live.drain() {
            t.end();
        }
    }

    /// Makes exactly `want` visible, later ones over earlier ones. Unchanged thumbnails are not touched.
    pub fn sync(&mut self, want: &[ThumbReq]) {
        for (i, q) in want.iter().enumerate() {
            let nth = |q: &ThumbReq| self.live.get(&(q.hwnd, q.dock)).map(|t| t.nth);
            let mine = nth(q);
            let retry_failed = self.live.get(&(q.hwnd, q.dock)).is_some_and(|t| t.id == 0);
            if retry_failed || (mine.is_some() && want[..i].iter().any(|o| o.rect.intersects(&q.rect) && nth(o) > mine)) {
                if let Some(mut t) = self.live.remove(&(q.hwnd, q.dock)) {
                    t.end();
                }
            }
            let t = self.live.entry((q.hwnd, q.dock)).or_insert_with(|| {
                self.count += 1;
                let id = unsafe { DwmRegisterThumbnail(self.dest, h(q.hwnd)) }.unwrap_or(0);
                Thumb { id, shown: None, nth: self.count }
            });
            let state = Some(thumb_state(q));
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
            if !alive {
                t.end();
            }
            alive
        });
    }
}

impl Thumb {
    fn end(&mut self) {
        if self.id != 0 {
            let id = std::mem::replace(&mut self.id, 0);
            unsafe {
                let _ = DwmUnregisterThumbnail(id);
            }
        }
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Whether this part of the screen shows no more than a few plain colours.
pub fn is_flat(r: R) -> bool {
    let (w, h) = (r.w.max(1.0) as i32, r.h.max(1.0) as i32);
    let mut px: Vec<u32> = vec![0; (w * h) as usize];
    unsafe {
        let screen = GetDC(None);
        let (dc, bmp) = (CreateCompatibleDC(screen), CreateCompatibleBitmap(screen, w, h));
        let old = SelectObject(dc, bmp);
        let copied = BitBlt(dc, 0, 0, w, h, screen, r.x as i32, r.y as i32, SRCCOPY).is_ok();
        SelectObject(dc, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        copied && lines == h && few_colours(&px)
    }
}

fn few_colours(px: &[u32]) -> bool {
    let mut seen: Vec<u32> = vec![];
    for p in px {
        if !seen.contains(p) {
            seen.push(*p);
            if seen.len() > 4 {
                return false;
            }
        }
    }
    true
}

fn thumb_state(q: &ThumbReq) -> (RECT, u8) {
    let rc = RECT {
        left: q.rect.x.round() as i32,
        top: q.rect.y.round() as i32,
        right: q.rect.right().round() as i32,
        bottom: q.rect.bottom().round() as i32,
    };
    (rc, (q.alpha.clamp(0.0, 1.0) * 255.0) as u8)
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

#[cfg(test)]
mod tests {
    #[test]
    fn an_app_has_more_than_a_few_colours() {
        assert!(super::few_colours(&[0; 500]) && super::few_colours(&[1, 2, 1, 3, 4, 2]));
        assert!(!super::few_colours(&[1, 2, 3, 4, 5]));
    }
}
