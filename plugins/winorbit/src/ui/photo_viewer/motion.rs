//! Moving things in the viewer with a finger or the mouse.
use orbit_core::{lerp, V2};

use super::PhotoViewer;
use crate::data::album::Kind;
use crate::ui::map::Map;

/// What a drag moves. Decided by where it begins and which way it goes first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Hold {
    /// Not known yet.
    Fresh,
    /// To the next or the previous file.
    Slide,
    /// Over a picture that is larger than the screen, or down a document.
    Pan,
    /// Down and away, or up for the facts.
    Pull,
    Strip,
    /// The place in a video.
    Film,
    Grid,
    Rail,
    Text,
}

impl PhotoViewer {
    pub(super) fn on_strip(&self) -> bool {
        self.hold == Some(Hold::Strip)
    }

    pub(super) fn on_film(&self) -> bool {
        self.hold == Some(Hold::Film)
    }

    pub(super) fn on_rail(&self) -> bool {
        self.hold == Some(Hold::Rail)
    }
}

impl Map {
    /// A drag begins here.
    pub fn grab_photo(&mut self, p: V2) {
        self.photo.wake();
        self.photo.pause();
        if self.photo.asks() {
            return;
        }
        let hold = if self.photo.grid {
            if self.rail().is_some_and(|r| r.0.contains(p)) { Hold::Rail } else { Hold::Grid }
        } else if self.over_film_bar(p) {
            Hold::Film
        } else if self.over_strip(p) && self.photo.items.len() > 1 {
            Hold::Strip
        } else {
            Hold::Fresh
        };
        (self.photo.hold, self.photo.pace) = (Some(hold), V2::default());
    }

    pub fn drag_photo(&mut self, p: V2, by: V2, dt: f64) {
        let Some(mut hold) = self.photo.hold else { return };
        self.photo.woken = self.photo.woken.max(self.photo.now - 1.0);
        let (k, was) = (1.0 - (-dt / 0.04).exp(), self.photo.pace);
        self.photo.pace = V2 { x: lerp(was.x, by.x / dt.max(1e-3), k), y: lerp(was.y, by.y / dt.max(1e-3), k) };
        let kind = self.photo.current().map(|m| m.kind);
        if hold == Hold::Fresh {
            if by == V2::default() {
                return;
            }
            let sideways = by.x.abs() > by.y.abs();
            hold = match kind {
                None => Hold::Pull,
                _ if self.photo.stage.close() => Hold::Pan,
                _ if sideways => Hold::Slide,
                Some(Kind::Text) => Hold::Text,
                _ if self.photo.stage.long() => Hold::Pan,
                _ => Hold::Pull,
            };
            self.photo.hold = Some(hold);
        }
        let step = self.strip_step();
        match hold {
            Hold::Fresh => {}
            Hold::Slide => self.slide_by(by.x),
            Hold::Pan => {
                // At the edge of a zoomed picture the same movement goes on to the next one.
                let past = if self.photo.slide.x == 0.0 { self.photo.stage.drag(by, dt) } else { by.x };
                if past != 0.0 && self.photo.stage.close() {
                    self.slide_by(past * 0.6);
                }
            }
            Hold::Pull => {
                self.photo.pull.x += by.y;
                self.photo.pull.v = 0.0;
            }
            Hold::Strip => {
                let v = &mut self.photo;
                v.strip.x = (v.strip.x - by.x / step).clamp(-0.4, v.items.len() as f64 - 0.6);
                v.strip.v = 0.0;
                let to = v.strip.x.round().max(0.0) as usize;
                v.jump(to);
            }
            Hold::Film => {
                self.pointer = p; // fingers do not move it otherwise
                self.hold_film(p.x, false);
            }
            Hold::Grid => self.photo.scroll.drag(-by.y, dt),
            Hold::Rail => {
                if let Some((track, h)) = self.rail() {
                    let share = (p.y - track.y - h.h / 2.0) / (track.h - h.h).max(1.0);
                    self.photo.scroll.put(share * self.photo.scroll.max);
                }
            }
            Hold::Text => {
                if let Some(m) = self.photo.current().map(|m| m.path.clone()) {
                    self.assets.reader.drag(&m, by.y);
                }
            }
        }
    }

    fn slide_by(&mut self, dx: f64) {
        let v = &mut self.photo;
        let end = v.slide.x + dx > 0.0 && v.index == 0 || v.slide.x + dx < 0.0 && v.index + 1 >= v.items.len();
        v.slide.x += if end { dx * 0.3 } else { dx };
        v.slide.v = dx;
    }

    /// The drag ends after it was still for `rest` seconds.
    pub fn drop_photo(&mut self, rest: f64) {
        let Some(hold) = self.photo.hold.take() else { return };
        if hold == Hold::Film {
            return self.hold_film(self.pointer.x, true);
        }
        let (w, h, s) = (self.vp.w, self.vp.h, self.s);
        let speed = if rest > 0.08 { V2::default() } else { self.photo.pace };
        let v = &mut self.photo;
        v.stage.let_go(rest);
        v.scroll.let_go(rest);
        if matches!(hold, Hold::Slide | Hold::Pan) && v.slide.x != 0.0 {
            // A short flick is enough, and a long pull without one as well.
            let by = v.slide.x + speed.x * 0.16;
            let to = if by < -w * 0.18 { 1 } else if by > w * 0.18 { -1 } else { 0isize };
            let next = v.index as isize + to;
            v.slide.v = speed.x;
            if to != 0 && (0..v.items.len() as isize).contains(&next) {
                v.index = next as usize;
                v.look();
                v.slide.x += to as f64 * (w + 48.0 * s);
            }
        }
        if hold == Hold::Pull {
            let by = v.pull.x + speed.y * 0.12;
            if by > h * 0.16 {
                self.back_from_photo();
            } else if by < -h * 0.1 && v.current().is_some() {
                (v.info, v.bare) = (true, false);
            }
        }
    }

    pub fn pinch_photo(&mut self, k: f64, at: V2, by: V2) {
        if self.photo.asks() {
            return;
        }
        if self.photo.grid {
            self.zoom_grid(k);
            return;
        }
        self.photo.hold = None;
        self.photo.pause();
        if self.photo.current().is_some_and(|m| m.kind != Kind::Text) {
            self.photo.stage.pinch(k, at, by);
        }
    }

    pub fn end_pinch_photo(&mut self) {
        let small = self.photo.stage.small();
        self.photo.stage.let_go(1.0);
        if small && !self.photo.grid {
            self.back_from_photo();
        }
    }

    /// Out of a picture: into the grid it was opened from, or back to the map.
    pub fn back_from_photo(&mut self) {
        if self.photo.asks() {
            self.photo.no_page();
        } else if self.photo.info {
            self.photo.info = false;
        } else if !self.photo.grid && self.photo.via_grid {
            self.photo.toggle_grid();
        } else {
            self.photo.close();
        }
    }

    /// Zooms with the wheel or the keyboard. False if there is no way further out.
    pub fn zoom_photo(&mut self, k: f64, at: V2) -> bool {
        self.photo.wake();
        if self.photo.grid {
            self.zoom_grid(k);
            return true;
        }
        self.photo.pause();
        if k < 1.0 && !self.photo.stage.close() {
            return false;
        }
        self.photo.stage.zoom_by(k, at);
        true
    }

    /// Scrolls a document or the grid. False if the file in front is not one that scrolls.
    pub fn scroll_photo(&mut self, dy: f64) -> bool {
        self.photo.wake();
        if self.photo.grid {
            self.photo.scroll.by(-dy);
            return true;
        }
        match self.photo.current().map(|m| (m.kind, m.path.clone())) {
            Some((Kind::Text, path)) => {
                self.assets.reader.drag(&path, dy);
                true
            }
            Some((Kind::Pdf, _)) if self.photo.stage.long() => {
                self.photo.stage.scroll(dy);
                true
            }
            _ => false,
        }
    }

    /// Between all of a picture and its own pixels.
    pub fn toggle_photo_zoom(&mut self, at: V2) {
        let area = self.photo_area();
        let own = self.photo.current().and_then(|m| self.photo.facts.get(&m.path)).and_then(|f| f.size);
        let shown = self.photo.stage.rect().w / self.photo.stage.zoom();
        let near = own.map_or(2.5, |(w, h)| w.max(h) as f64 / shown.max(1.0)).clamp(2.0, 6.0);
        if area.contains(at) && self.photo.current().is_some_and(|m| matches!(m.kind, Kind::Photo | Kind::Pdf)) {
            self.photo.stage.toggle(near, at);
        }
    }
}
