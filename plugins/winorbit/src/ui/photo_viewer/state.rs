//! What happens in the viewer by itself: motion, loading, and the slideshow.
use orbit_core::{Spring, R, V2};

use super::film::ROOM;
use super::{PhotoViewer, AWAKE, SLIDE};
use crate::data::album::{self, Kind, Media};
use crate::data::loader::{ImgSrc, Msg};
use crate::sys::pdf;
use crate::ui::map::Map;
use crate::ui::world::Thing;

/// Seconds that two pictures of a slideshow overlap.
pub(super) const CROSS: f64 = 1.1;

impl PhotoViewer {
    /// Whoever takes over from the slideshow wants to stay.
    pub fn pause(&mut self) {
        (self.next_slide, self.under) = (None, None);
    }

    /// Advances everything. Returns true while something moves.
    pub(super) fn tick(&mut self, dt: f64, now: f64, still: bool) -> bool {
        self.now = now;
        let on = |b: bool| b as u8 as f64;
        let mut moving = self.show.settle(on(self.open), if still { 60.0 } else { 17.0 }, dt, 0.002);
        if !self.visible() {
            return moving;
        }
        moving |= self.grid_k.settle(on(self.grid), 17.0, dt, 0.002);
        moving |= self.bare_k.settle(on(self.bare), 17.0, dt, 0.002);
        moving |= self.info_k.settle(on(self.info && !self.grid), 22.0, dt, 0.002);
        let awake = self.open && (self.grid || self.info || self.asks() || now < self.woken + AWAKE);
        moving |= self.chrome.settle(on(awake), if awake { 24.0 } else { 9.0 }, dt, 0.004);
        moving |= self.strip.settle(self.index as f64, 15.0, dt, 0.002);
        moving |= self.turn.settle(0.0, 16.0, dt, 0.05);
        if self.hold.is_none() {
            moving |= self.slide.settle(0.0, 16.0, dt, 0.4);
            moving |= self.pull.settle(0.0, 18.0, dt, 0.4);
        }
        moving |= self.stage.step(dt);
        moving |= self.scroll.step(dt);
        if self.next_slide.is_some_and(|t| now >= t) {
            self.next_picture();
            moving = true;
        }
        if self.under.as_ref().is_some_and(|u| now > u.1 + CROSS) {
            self.under = None;
        }
        // A running slideshow drifts all the time.
        moving | self.under.is_some() | (self.next_slide.is_some() && !still)
    }

    /// Seconds until something changes by itself although nothing moves.
    pub fn next_change(&self) -> Option<f64> {
        if !self.open {
            return None;
        }
        let fades = (self.chrome.x > 0.5 && !self.grid && !self.info).then_some(self.woken + AWAKE - self.now);
        let slide = self.next_slide.map(|t| t - self.now);
        [fades, slide].into_iter().flatten().reduce(f64::min).map(|t| t.max(0.0))
    }

    /// The slideshow goes on with the next picture, and from the last to the first.
    fn next_picture(&mut self) {
        let n = self.items.len();
        let next = (1..=n).map(|d| (self.index + d) % n).find(|&i| self.items[i].kind == Kind::Photo);
        let Some(to) = next else {
            self.next_slide = None;
            return;
        };
        let was = self.current().cloned();
        self.index = to;
        self.look();
        (self.next_slide, self.under) = (Some(self.now + SLIDE), was.map(|m| (m, self.now)));
        self.strip = Spring::at(to as f64);
        crate::sys::settings::keep_display_on();
    }
}

/// A photo as large as it can be had. Formats that are not decoded here come from Windows.
pub(super) fn picture(m: &Media) -> ImgSrc {
    if m.kind == Kind::Photo { ImgSrc::File(m.path.clone()) } else { ImgSrc::Thumb(m.path.clone()) }
}

impl Map {
    /// Opens a file in the viewer. It grows out of its card, if that is on the screen.
    pub fn view(&mut self, path: &str) {
        let from = self.card_of(path);
        if let Some(dir) = self.photo.open_path(path, from, self.now) {
            self.assets.loader.task(move || Msg::Album(album::read(dir)));
        }
        // Who opens a video wants to see it. On the way through a folder they wait to be asked.
        self.toggle_film();
    }

    /// Opens a folder as a grid of what is in it.
    pub fn view_folder(&mut self, dir: &std::sync::Arc<str>) {
        let from = self.hits.iter().rev().find(|h| matches!(&h.thing, Some(Thing::Folder(p)) if p == dir)).map(|h| h.rect);
        self.photo.open_folder(dir, from, self.now);
        let dir = dir.clone();
        self.assets.loader.task(move || Msg::Album(album::read(dir)));
    }

    /// Where the card of a file is on the screen.
    pub(super) fn card_of(&self, path: &str) -> Option<R> {
        let is = |t: &Thing| matches!(t, Thing::File(p) if p.eq_ignore_ascii_case(path));
        let r = self.hits.iter().rev().find(|h| h.thing.as_ref().is_some_and(is))?.rect;
        r.intersects(&self.vp).then_some(r)
    }

    pub(in crate::ui) fn tick_photo(&mut self, dt: f64) -> bool {
        let was = self.photo.open;
        let moving = self.photo.tick(dt, self.now, self.still) | self.tick_film();
        if was {
            self.ask_about_current();
            if let (false, Some(m)) = (self.photo.grid, self.photo.current()) {
                let card = self.card_of(&m.path.clone());
                self.photo.from = card.or(self.photo.from.filter(|_| self.photo.items.len() < 2));
            }
        }
        moving
    }

    /// What the current file is like inside, once the user has settled on it.
    fn ask_about_current(&mut self) {
        let v = &mut self.photo;
        let Some(m) = v.items.get(v.index).cloned() else { return };
        let settled = (v.strip.x - v.index as f64).abs() < 0.4;
        if !settled || v.asked.as_ref() == Some(&m.path) {
            return;
        }
        v.asked = Some(m.path.clone());
        if !v.facts.contains_key(&m.path) {
            let m = m.clone();
            self.assets.loader.task(move || Msg::Facts(album::facts(&m)));
        }
        if m.kind == Kind::Pdf && !v.pages.contains_key(&m.path) {
            let path = m.path;
            self.assets.loader.task(move || {
                let pages = pdf::pages(&path).unwrap_or_else(|e| {
                    crate::store::log(&format!("pdf: {e}"));
                    vec![]
                });
                Msg::Pages(path, pages)
            });
        }
    }

    /// Where a picture can be. It gets the whole screen once the controls are sent away.
    pub(super) fn photo_area(&self) -> R {
        let (s, b) = (self.ui(), self.photo.bare_k.x.clamp(0.0, 1.0));
        let (top, bottom) = (66.0 * s * (1.0 - b), (104.0 + if self.is_video() { ROOM } else { 0.0 }) * s * (1.0 - b));
        let side = 340.0 * s * self.photo.info_k.x.clamp(0.0, 1.0) * (self.vp.w > 900.0 * s) as u8 as f64;
        R::new(0.0, top, self.vp.w - side, self.vp.h - top - bottom)
    }

    /// Whether the resting pointer is on the film strip.
    pub fn over_strip(&self, p: V2) -> bool {
        let v = &self.photo;
        v.open && !v.grid && v.chrome.x > 0.5 && self.strip_rect().contains(p)
    }
}
