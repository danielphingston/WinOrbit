//! In-home photo viewer: browse and swipe through photos from an open folder without leaving Home.
use std::path::Path;
use std::sync::Arc;

use orbit_core::{Spring, R, V2};

use super::a;
use super::cards::Hit;
use super::hud::Action;
use super::map::Map;
use crate::data::files;
use crate::data::loader::ImgSrc;
use crate::sys::gfx::{Align, Font, Gfx};

#[derive(Debug, Clone, PartialEq)]
pub enum PhotoAct {
    Prev,
    Next,
    Close,
    OpenExternal,
    Backdrop,
    Body,
}

#[derive(Default)]
pub struct PhotoViewer {
    pub open: bool,
    pub photos: Vec<Arc<str>>,
    pub index: usize,
    pub zoom: f64,
    pub pan: V2,
    pub slide: Spring,
    pub show: Spring,
}

impl PhotoViewer {
    pub fn open_path(&mut self, path: &str) {
        let mut photos = Path::new(path)
            .parent()
            .and_then(|p| p.to_str())
            .map(files::list_photos)
            .unwrap_or_default();
        let index = match photos.iter().position(|p| p.eq_ignore_ascii_case(path)) {
            Some(i) => i,
            None => {
                photos.insert(0, path.into());
                0
            }
        };
        self.photos = photos;
        self.index = index;
        self.zoom = 1.0;
        self.pan = V2::default();
        self.slide = Spring::at(0.0);
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.zoom = 1.0;
        self.pan = V2::default();
    }

    pub fn visible(&self) -> bool {
        self.open || self.show.x > 0.01
    }

    pub fn current(&self) -> Option<&Arc<str>> {
        self.photos.get(self.index)
    }

    pub fn neighbor(&self, delta: isize) -> Option<&Arc<str>> {
        let n = self.photos.len();
        if n < 2 {
            return None;
        }
        let i = (self.index as isize + delta).rem_euclid(n as isize) as usize;
        self.photos.get(i)
    }

    /// Moves forward (`delta > 0`) or backward (`delta < 0`) with wrap-around and slide animation.
    pub fn step(&mut self, delta: isize, vp_w: f64) -> bool {
        let n = self.photos.len();
        if n < 2 {
            return false;
        }
        self.index = (self.index as isize + delta).rem_euclid(n as isize) as usize;
        self.zoom = 1.0;
        self.pan = V2::default();
        self.slide = Spring::at(if delta > 0 { vp_w * 0.28 } else { -vp_w * 0.28 });
        true
    }

    pub fn jump(&mut self, first: bool) {
        if self.photos.is_empty() {
            return;
        }
        self.index = if first { 0 } else { self.photos.len() - 1 };
        self.zoom = 1.0;
        self.pan = V2::default();
        self.slide = Spring::at(0.0);
    }

    pub fn drag(&mut self, dx: f64, dy: f64) {
        if self.zoom > 1.02 {
            self.pan.x += dx;
            self.pan.y += dy;
        } else {
            self.slide.x += dx;
            self.slide.v = 0.0;
        }
    }

    /// Finishes a swipe drag: advances if pulled past the threshold, otherwise glides back.
    pub fn end_drag(&mut self, vp_w: f64) -> bool {
        if self.zoom > 1.02 || self.photos.len() < 2 {
            return false;
        }
        let threshold = (vp_w * 0.14).clamp(60.0, 180.0);
        if self.slide.x < -threshold {
            self.index = (self.index + 1) % self.photos.len();
            self.slide.x += vp_w;
            self.slide.v = 0.0;
            true
        } else if self.slide.x > threshold {
            self.index = (self.index + self.photos.len() - 1) % self.photos.len();
            self.slide.x -= vp_w;
            self.slide.v = 0.0;
            true
        } else {
            false
        }
    }

    pub fn pinch(&mut self, factor: f64, dx: f64, dy: f64) {
        let next = (self.zoom * factor).clamp(1.0, 5.0);
        self.zoom = next;
        if next <= 1.02 {
            self.zoom = 1.0;
            self.pan = V2::default();
        } else {
            self.pan.x += dx;
            self.pan.y += dy;
        }
    }

    pub fn toggle_zoom(&mut self) {
        if self.zoom > 1.1 {
            self.zoom = 1.0;
            self.pan = V2::default();
        } else {
            self.zoom = 2.2;
            self.pan = V2::default();
        }
    }

    pub fn tick(&mut self, dt: f64, dragging: bool) -> bool {
        let fade = self.show.settle(self.open as u8 as f64, 28.0, dt, 0.004);
        let slide = if dragging { false } else { self.slide.settle(0.0, 26.0, dt, 0.5) };
        fade || slide
    }
}

fn photo_src(path: &Arc<str>) -> ImgSrc {
    if files::is_picture(path) { ImgSrc::File(path.clone()) } else { ImgSrc::Thumb(path.clone()) }
}

impl Map {
    pub fn draw_photo_viewer(&mut self, g: &mut Gfx) {
        let k = self.photo.show.x.clamp(0.0, 1.0);
        if k <= 0.01 {
            return;
        }
        let (s, t, vp) = (self.s, self.theme_now(), self.vp);
        let ptr = self.pointer;
        g.fill(&vp, 0.0, a(t.bg, 0.90 * k));
        if self.photo.open {
            self.hud_hits.push(Hit { rect: vp, act: Action::Photo(PhotoAct::Backdrop), thing: None });
        }

        let top_h = 56.0 * s;
        let bot_h = 44.0 * s;
        let stage = R::new(vp.x + 24.0 * s, vp.y + top_h + 8.0 * s, vp.w - 48.0 * s, vp.h - top_h - bot_h - 16.0 * s);
        let req = stage.w.max(stage.h).max(1024.0);
        let slide_x = self.photo.slide.x;
        let zoom = self.photo.zoom.max(1.0);
        let pan = self.photo.pan;

        // Pre-warm neighbors so swiping is instantaneous.
        let cur = self.photo.current().cloned();
        let prev = self.photo.neighbor(-1).cloned();
        let next = self.photo.neighbor(1).cloned();
        if slide_x.abs() <= 2.0 {
            for p in [prev.as_ref(), next.as_ref()].into_iter().flatten() {
                let _ = self.assets.image(&photo_src(p), req);
            }
        }
        let mut draw_one = |path: &Arc<str>, offset_x: f64, zoomed: bool| {
            let src = photo_src(path);
            let (img, fade) = self.assets.image(&src, req)?;
            let mut r = stage.fit(img.w as f64 / img.h as f64);
            if zoomed {
                r = r.scaled(zoom);
                r.x += pan.x;
                r.y += pan.y;
            }
            r.x += offset_x;
            g.draw_image(img, &r, 8.0 * s, (fade as f64 * k) as f32);
            Some(r)
        };

        g.push_clip(&stage);
        if slide_x > 2.0 {
            if let Some(p) = &prev {
                let _ = draw_one(p, slide_x - vp.w, false);
            }
        } else if slide_x < -2.0 {
            if let Some(p) = &next {
                let _ = draw_one(p, slide_x + vp.w, false);
            }
        }
        if let Some(p) = &cur {
            if let Some(r) = draw_one(p, slide_x, true) {
                if self.photo.open {
                    self.hud_hits.push(Hit { rect: r, act: Action::Photo(PhotoAct::Body), thing: None });
                }
            } else {
                g.text("Loading photo…", Font::Body, 16.0 * s, stage.center().x, stage.center().y - 10.0 * s, 240.0 * s, Align::Center, a(t.muted, k));
            }
        }
        g.pop_clip();

        // Top bar: title, counter, Open in app, Close.
        let bar = R::new(16.0 * s, 10.0 * s, vp.w - 32.0 * s, 40.0 * s);
        g.fill(&bar, 10.0 * s, a(t.card, 0.92 * k));
        g.stroke(&bar, 10.0 * s, s, a(t.border, 0.55 * k));
        let title = cur.as_deref().and_then(|p| p.rsplit('\\').next()).unwrap_or("");
        let count = format!("{} / {}", self.photo.index + 1, self.photo.photos.len().max(1));
        let px = 14.0 * s;
        let ty = bar.center().y - px * 0.68;
        let close_r = R::new(bar.right() - 40.0 * s, bar.y + 4.0 * s, 34.0 * s, 32.0 * s);
        let open_w = g.text_width("Open in app", Font::Body, 13.0 * s) + 24.0 * s;
        let open_r = R::new(close_r.x - open_w - 8.0 * s, bar.y + 4.0 * s, open_w, 32.0 * s);
        let cnt_w = g.text_width(&count, Font::Mono, 13.0 * s) + 18.0 * s;
        g.text(title, Font::Bold, px, bar.x + 14.0 * s, ty, (open_r.x - bar.x - cnt_w - 28.0 * s).max(60.0 * s), Align::Left, a(t.text, k));
        g.text(&count, Font::Mono, 13.0 * s, open_r.x - 14.0 * s, ty + s, cnt_w, Align::Right, a(t.muted, k));

        let pill = |g: &mut Gfx, r: R, label: &str, act: PhotoAct, hits: &mut Vec<Hit>, open: bool| {
            let hi = r.contains(ptr);
            g.fill(&r, 8.0 * s, a(if hi { t.accent } else { t.card_hi }, if hi { 0.25 * k } else { 0.9 * k }));
            g.stroke(&r, 8.0 * s, s, a(if hi { t.accent } else { t.border }, 0.75 * k));
            g.text(label, Font::Body, 13.0 * s, r.center().x, r.center().y - 13.0 * s * 0.68, r.w, Align::Center, a(if hi { t.accent } else { t.text }, k));
            if open {
                hits.push(Hit { rect: r, act: Action::Photo(act), thing: None });
            }
        };
        pill(g, open_r, "Open in app", PhotoAct::OpenExternal, &mut self.hud_hits, self.photo.open);
        pill(g, close_r, "✕", PhotoAct::Close, &mut self.hud_hits, self.photo.open);

        // Left / right navigation chevrons when folder has multiple photos.
        if self.photo.photos.len() > 1 {
            let sz = 46.0 * s;
            let cy = stage.center().y - sz * 0.5;
            let lr = R::new(18.0 * s, cy, sz, sz);
            let rr = R::new(vp.w - 18.0 * s - sz, cy, sz, sz);
            for (r, ch, act) in [(lr, "‹", PhotoAct::Prev), (rr, "›", PhotoAct::Next)] {
                let hi = r.contains(ptr);
                g.fill(&r, sz * 0.5, a(t.card, if hi { 0.95 * k } else { 0.78 * k }));
                g.stroke(&r, sz * 0.5, s, a(if hi { t.accent } else { t.border }, 0.8 * k));
                g.text(ch, Font::Bold, 26.0 * s, r.center().x, r.center().y - 19.0 * s, sz, Align::Center, a(if hi { t.accent } else { t.text }, k));
                if self.photo.open {
                    self.hud_hits.push(Hit { rect: r, act: Action::Photo(act), thing: None });
                }
            }
        }

        let hint = if self.photo.photos.len() > 1 {
            "Swipe, ←/→ or wheel to browse   ·   Pinch or double-tap to zoom   ·   Esc to close"
        } else {
            "Pinch or double-tap to zoom   ·   Esc to close"
        };
        g.text(hint, Font::Body, 12.5 * s, vp.w * 0.5, vp.h - 28.0 * s, vp.w - 40.0 * s, Align::Center, a(t.muted, 0.9 * k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swipe_and_step_wrap_across_folder_photos() {
        let mut pv = PhotoViewer {
            open: true,
            photos: vec!["a.jpg".into(), "b.jpg".into(), "c.jpg".into()],
            index: 0,
            zoom: 1.0,
            ..Default::default()
        };
        assert!(pv.step(-1, 1000.0));
        assert_eq!(pv.index, 2);
        pv.slide = Spring::at(0.0);
        pv.drag(-200.0, 0.0);
        assert!(pv.end_drag(1000.0));
        assert_eq!(pv.index, 0);
        pv.slide = Spring::at(0.0);
        pv.drag(40.0, 0.0);
        assert!(!pv.end_drag(1000.0));
        assert_eq!(pv.index, 0);
    }

    #[test]
    fn pinch_and_toggle_zoom_clamp_cleanly() {
        let mut pv = PhotoViewer { open: true, zoom: 1.0, ..Default::default() };
        pv.toggle_zoom();
        assert!((pv.zoom - 2.2).abs() < 1e-6);
        pv.pinch(10.0, 20.0, -10.0);
        assert_eq!(pv.zoom, 5.0);
        pv.pinch(0.1, 0.0, 0.0);
        assert_eq!(pv.zoom, 1.0);
        assert_eq!(pv.pan, V2::default());
    }
}
