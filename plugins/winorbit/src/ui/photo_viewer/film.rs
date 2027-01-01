//! A video that plays in the viewer, and its controls.
use std::sync::Arc;

use orbit_core::{R, V2};

use super::PhotoAct;
use crate::data::album::Kind;
use crate::sys::gfx::{Align, Font, Gfx, Image};
use crate::sys::video::{Frame, Now, Video};
use crate::ui::a;
use crate::ui::map::Map;

/// Height of the bar with the controls, in logical pixels, and the space it takes.
const BAR: f64 = 44.0;
pub(super) const ROOM: f64 = 56.0;

pub(super) struct Film {
    path: Arc<str>,
    video: Video,
    now: Now,
    /// The textures that were opened so far, by their place, and one that was copied.
    images: Vec<(isize, Image)>,
    copied: Option<(u64, Image)>,
    /// Where the user holds the bar, from 0 to 1.
    held: Option<f64>,
    awake: f64,
}

impl Film {
    /// The picture to draw now.
    fn image(&mut self, g: &Gfx) -> Option<&Image> {
        match self.now.frame.clone()? {
            Frame::Copied(p) => {
                if self.copied.as_ref().map(|c| c.0) != Some(self.now.serial) {
                    self.copied = Some((self.now.serial, g.image(&p).ok()?));
                }
                self.copied.as_ref().map(|c| &c.1)
            }
            Frame::Shared(handle, _) => {
                if let Some(i) = self.images.iter().position(|i| i.0 == handle) {
                    return Some(&self.images[i].1);
                }
                match g.shared_image(handle) {
                    Ok(i) => {
                        self.images.truncate(8);
                        self.images.insert(0, (handle, i));
                        Some(&self.images[0].1)
                    }
                    Err(e) => {
                        crate::store::log(&format!("video: {e}"));
                        self.now.frame = None;
                        self.video.copy_instead();
                        None
                    }
                }
            }
        }
    }

    pub fn size(&self) -> Option<(u32, u32)> {
        Some(self.now.size).filter(|s| s.0 > 0 && s.1 > 0)
    }
}

/// 83.4 as 1:23.
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl super::PhotoViewer {
    /// The graphics card was reset, and with it all that was opened on it.
    pub fn reset_gpu(&mut self) {
        if let Some(f) = &mut self.film {
            (f.images, f.copied) = (vec![], None);
        }
    }
}

impl Map {
    pub(super) fn is_video(&self) -> bool {
        self.photo.current().is_some_and(|m| m.kind == Kind::Video)
    }

    /// Plays the video in front, or lets it rest.
    pub fn toggle_film(&mut self) {
        let Some(m) = self.photo.current().filter(|m| m.kind == Kind::Video).cloned() else { return };
        self.photo.wake();
        match &mut self.photo.film {
            Some(f) if f.path == m.path && !f.now.failed => {
                let on = !f.now.playing;
                f.video.set_playing(on);
            }
            _ => {
                let video = Video::play(&m.path, self.photo.muted);
                let now = video.now();
                self.photo.film = Some(Film { path: m.path, video, now, images: vec![], copied: None, held: None, awake: 0.0 });
            }
        }
    }

    /// Looks at how the video is doing. True while there is something new to draw.
    pub(super) fn tick_film(&mut self) -> bool {
        let v = &mut self.photo;
        let wanted = v.open && !v.grid;
        let here = v.items.get(v.index).map(|m| &m.path);
        if v.film.as_ref().is_some_and(|f| !wanted || Some(&f.path) != here) {
            v.film = None;
        }
        let Some(f) = &mut v.film else { return false };
        let was = f.now.serial;
        f.now = f.video.now();
        if f.now.playing && v.now > f.awake {
            f.awake = v.now + 30.0;
            crate::sys::settings::keep_display_on();
        }
        f.now.playing || f.now.seeking || f.held.is_some() || f.now.serial != was
    }

    /// Draws the picture of the video over the still one. False if there is none yet.
    pub(super) fn draw_film(&mut self, g: &mut Gfx, path: &str, r: &R, alpha: f64) {
        let radius = 3.0 * self.s;
        if let Some(img) = self.photo.film.as_mut().filter(|f| &*f.path == path).and_then(|f| f.image(g)) {
            g.draw_image(img, r, radius, alpha as f32);
        }
    }

    /// The bar, and the part of it that shows how far the video is.
    fn film_bar(&self) -> (R, R) {
        let (s, area) = (self.ui(), self.photo_area());
        let y = self.strip_rect().y - (BAR + 8.0) * s;
        let bar = R::centered(V2 { x: area.center().x, y: y + BAR * s / 2.0 }, (area.w - 24.0 * s).min(860.0 * s), BAR * s);
        (bar, R::new(bar.x + 116.0 * s, bar.y, bar.w - 236.0 * s, bar.h))
    }

    pub(super) fn over_film_bar(&self, p: V2) -> bool {
        self.is_video() && self.photo.film.is_some() && self.photo.chrome.x > 0.5 && self.film_bar().1.inset(-8.0 * self.ui()).contains(p)
    }

    /// Goes to the place in the video that belongs to this point of the bar.
    pub fn hold_film(&mut self, x: f64, ends: bool) {
        let track = self.film_bar().1;
        let Some(f) = &mut self.photo.film else { return };
        let to = ((x - track.x) / track.w).clamp(0.0, 1.0);
        f.held = (!ends).then_some(to);
        // While the bar is held the picture follows as fast as it can.
        if ends || !f.now.seeking {
            f.video.seek(to * f.now.length);
            (f.now.seeking, f.now.at) = (true, to * f.now.length);
        }
    }

    pub fn skip_film(&mut self, by: f64) {
        self.photo.wake();
        if let Some(f) = &mut self.photo.film {
            let to = (f.now.at + by).clamp(0.0, f.now.length);
            f.video.seek(to);
            f.now.at = to;
        }
    }

    pub fn mute_film(&mut self) {
        self.photo.muted = !self.photo.muted;
        if let Some(f) = &self.photo.film {
            f.video.mute(self.photo.muted);
        }
    }

    pub(super) fn draw_film_bar(&mut self, g: &mut Gfx, alpha: f64) {
        let (s, t, area) = (self.ui(), self.theme_now(), self.photo_area());
        let now = self.photo.film.as_ref().map(|f| f.now.clone());
        let playing = now.as_ref().is_some_and(|n| n.playing);
        let failed = now.as_ref().is_some_and(|n| n.failed);
        if failed {
            self.bubble(g, "This video cannot be played here", V2 { x: area.center().x, y: area.center().y - 60.0 * s }, Align::Center, alpha);
        }
        if !playing && !self.photo.on_film() {
            let c = area.center();
            let size = 76.0 * s;
            let r = if failed { R::centered(c, 200.0 * s, 46.0 * s) } else { R::centered(c, size, size) };
            let hover = r.contains(self.pointer);
            g.fill(&r, r.h / 2.0, a(if failed { t.accent } else { t.card }, if hover { 0.98 } else { 0.8 } * alpha));
            if failed {
                g.text("Open in its app", Font::Bold, 15.0 * s, c.x, c.y - 10.2 * s, r.w, Align::Center, a(t.bg, alpha));
            } else {
                let px = 30.0 * s;
                g.text("\u{E768}", Font::Icon, px, c.x + 2.0 * s, c.y - px * 0.5, size, Align::Center, a(if hover { t.accent } else { t.text }, alpha));
            }
            self.photo_hit(r, if failed { PhotoAct::OpenExternal } else { PhotoAct::Play }, alpha);
        }
        let Some(n) = now.filter(|n| n.ready && !n.failed) else { return };
        let (bar, track) = self.film_bar();
        g.fill(&bar, 13.0 * s, a(t.card, 0.92 * alpha));
        self.photo_hit(bar, PhotoAct::Body, alpha);
        let left = R::new(bar.x + 4.0 * s, bar.y, bar.h, bar.h);
        let right = R::new(bar.right() - bar.h - 4.0 * s, bar.y, bar.h, bar.h);
        let sound = if self.photo.muted { "\u{E74F}" } else { "\u{E767}" };
        for (r, glyph, act) in [(left, if playing { "\u{E769}" } else { "\u{E768}" }, PhotoAct::Play), (right, sound, PhotoAct::Mute)] {
            let ink = if r.contains(self.pointer) { t.accent } else { t.text };
            let px = 17.0 * s;
            g.text(glyph, Font::Icon, px, r.center().x, r.center().y - px * 0.5, r.w, Align::Center, a(ink, alpha));
            self.photo_hit(r, act, alpha);
        }
        let held = self.photo.film.as_ref().and_then(|f| f.held);
        let k = held.unwrap_or(if n.length > 0.0 { n.at / n.length } else { 0.0 }).clamp(0.0, 1.0);
        let (y, px) = (bar.center().y, 13.0 * s);
        g.text(&clock(k * n.length), Font::Mono, px, track.x - 14.0 * s, y - px * 0.66, 80.0 * s, Align::Right, a(t.text, alpha));
        g.text(&clock(n.length), Font::Mono, px, track.right() + 14.0 * s, y - px * 0.66, 80.0 * s, Align::Left, a(t.text2, alpha));
        let at = V2 { x: track.x + track.w * k, y };
        g.bar(V2 { x: track.x, y }, V2 { x: track.right(), y }, 4.0 * s, a(t.muted, 0.45 * alpha));
        g.bar(V2 { x: track.x, y }, at, 4.0 * s, a(t.accent, alpha));
        let hover = held.is_some() || track.contains(self.pointer);
        g.disc(at, if hover { 8.5 } else { 6.0 } * s, a(t.accent, alpha));
        self.photo_hit(track.inset(-8.0 * s), PhotoAct::Seek, alpha);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_read_as_on_a_clock() {
        assert_eq!([0.0, 9.9, 83.4, 3725.0].map(super::clock), ["0:00", "0:09", "1:23", "1:02:05"]);
    }
}
