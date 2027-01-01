//! Draws the file in front: a picture, the pages of a document, or a text.
use orbit_core::gallery::Grid;
use orbit_core::{lerp, smooth, R, V2};

use super::state::{picture, CROSS};
use super::{PhotoAct, SLIDE};
use crate::data::album::{Kind, Media};
use crate::data::loader::ImgSrc;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::ui::a;
use crate::ui::cards::{draw_text, Hit};
use crate::ui::hud::Action;
use crate::ui::map::Map;

/// Between two pages, and between two pictures while swiping, in logical pixels.
const PAGE_GAP: f64 = 14.0;
const PICTURE_GAP: f64 = 48.0;

impl Map {
    pub fn draw_photo_viewer(&mut self, g: &mut Gfx) {
        let k = self.photo.show.x.clamp(0.0, 1.0);
        if k <= 0.005 {
            return;
        }
        let (t, vp) = (self.theme_now(), self.vp);
        let dark = [t.bg[0] * 0.5, t.bg[1] * 0.5, t.bg[2] * 0.5, 1.0];
        // While it is pulled away the map shows through.
        let pulled = 1.0 - 0.55 * smooth(0.0, vp.h * 0.4, self.photo.pull.x.abs());
        g.fill(&vp, 0.0, a(dark, smooth(0.0, 0.7, k) * pulled));
        if self.photo.open {
            self.hud_hits.push(Hit { rect: vp, act: Action::Photo(PhotoAct::Backdrop), thing: None });
        }
        let gk = self.photo.grid_k.x.clamp(0.0, 1.0);
        let grid = self.grid();
        if gk > 0.005 {
            self.draw_library(g, &grid, k * smooth(0.15, 1.0, gk));
        }
        if gk < 0.995 {
            self.draw_current(g, &grid, k, gk);
        }
        if self.photo.open || k > 0.3 {
            self.draw_controls(g, k);
        }
        self.draw_question(g, k);
    }

    fn draw_current(&mut self, g: &mut Gfx, grid: &Grid, k: f64, gk: f64) {
        let Some(m) = self.photo.current().cloned() else {
            return self.nothing(g, "Nothing here to show", k * (1.0 - gk));
        };
        let (s, vp, area) = (self.ui(), self.vp, self.photo_area());
        let (size, closest) = (self.size_of(&m, area), self.closest(&m, area));
        self.photo.stage.set(area, size, closest);
        // Out of its card on the map, and into its place in the grid.
        let cell = (gk > 0.0).then(|| self.on_screen_cell(grid, self.photo.index));
        let from = self.photo.from;
        let place = |r: R| {
            let r = cell.map_or(r, |c| r.lerp(&c, gk));
            from.map_or_else(|| r.scaled(lerp(0.92, 1.0, k)), |f| f.lerp(&r, k))
        };
        let alpha = if from.is_some() { smooth(0.0, 0.25, k) } else { k };
        let (dx, dy) = (self.photo.slide.x, self.photo.pull.x);
        let away = 1.0 - 0.25 * smooth(0.0, vp.h * 0.5, dy.abs());

        // The neighbours follow the finger.
        let step = vp.w + PICTURE_GAP * s;
        if gk == 0.0 {
            for (d, near) in [(-1isize, dx > 1.0), (1, dx < -1.0)] {
                let Some(n) = self.photo.index.checked_add_signed(d).and_then(|i| self.photo.items.get(i)).cloned() else { continue };
                if near {
                    let r = R { x: area.x + dx + d as f64 * step, ..area };
                    self.poster(g, &n, &r, k);
                } else if self.photo.strip.x.fract().abs() < 0.2 {
                    // Ready before it is asked for.
                    let _ = self.assets.image(&picture(&n), area.w.max(area.h));
                }
            }
        }
        if let Some((u, at)) = self.photo.under.clone() {
            let gone = smooth(0.0, CROSS, self.now - at);
            self.poster(g, &u, &area, k * (1.0 - smooth(0.5, 1.0, gone)));
        }
        let shift = |r: R| R { x: r.x + dx, y: r.y + dy, ..r };
        match m.kind {
            Kind::Text => {
                let r = shift(self.text_rect(area));
                let t = self.theme_now();
                if !draw_text(g, &mut self.assets, &t, &vp, s, r, &m.path, k * (1.0 - gk), true) {
                    self.poster(g, &m, &shift(area), k);
                }
            }
            Kind::Pdf if self.photo.pages.get(&m.path).is_some_and(|p| !p.is_empty()) => {
                self.draw_pages(g, &m, dx, dy, k * (1.0 - gk));
                if gk > 0.0 || k < 1.0 {
                    self.poster_at(g, &m, place(area.fit(0.75)), alpha * gk.max(1.0 - k));
                }
            }
            _ => {
                let mut r = self.photo.stage.rect();
                if let Some(next) = self.photo.next_slide.filter(|_| !self.still) {
                    // Hardly noticed, but a slideshow without it looks frozen.
                    r = r.scaled(1.0 + 0.05 * (1.0 - (next - self.now) / SLIDE).clamp(0.0, 1.0));
                }
                let fade = self.photo.under.as_ref().map_or(1.0, |u| smooth(0.0, CROSS, self.now - u.1));
                let r = place(shift(r).scaled(away));
                if !self.poster_at(g, &m, r, alpha * fade) && !self.is_video() {
                    self.stand_in(g, &m, &shift(area), k * (1.0 - gk));
                }
                self.draw_film(g, &m.path, &r, alpha);
            }
        }
        if self.photo.open && gk < 0.5 {
            let r = if matches!(m.kind, Kind::Text) { self.text_rect(area) } else { self.photo.stage.rect() };
            self.hud_hits.push(Hit { rect: shift(r), act: Action::Photo(PhotoAct::Body), thing: None });
            if let Some(rect) = self.photo.open_button.take() {
                self.hud_hits.push(Hit { rect, act: Action::Photo(PhotoAct::OpenExternal), thing: None });
            }
        }
    }

    /// How large a file is shown when all of it is seen. A document only fits in its width.
    fn size_of(&mut self, m: &Media, area: R) -> V2 {
        let s = self.ui();
        if m.kind == Kind::Text {
            return V2 { x: area.w, y: area.h };
        }
        if let Some(pages) = self.photo.pages.get(&m.path).filter(|p| !p.is_empty()) {
            let w = self.page_width(area);
            let high: f64 = pages.iter().map(|p| w * p.1 as f64 / p.0 as f64 + PAGE_GAP * s).sum();
            return V2 { x: w, y: high + PAGE_GAP * s };
        }
        let Some(aspect) = self.aspect(m) else { return V2::default() };
        let aspect = if self.photo.mark(&m.path).turn % 2 == 1 { 1.0 / aspect } else { aspect };
        let mut r = area.fit(aspect);
        // Small ones are not blown up to a blur.
        if let Some((w, h)) = self.photo.facts.get(&m.path).and_then(|f| f.size) {
            r = r.scaled((w.max(h) as f64 * 3.0 * s / r.w.max(r.h)).min(1.0));
        }
        V2 { x: r.w, y: r.h }
    }

    fn page_width(&self, area: R) -> f64 {
        (area.w - 40.0 * self.ui()).min(1000.0 * self.ui()).min(area.h * 1.25)
    }

    fn text_rect(&self, area: R) -> R {
        R::centered(area.center(), (area.w - 40.0 * self.ui()).min(1000.0 * self.ui()), area.h)
    }

    /// The largest zoom that makes sense: twice as large as its own pixels.
    fn closest(&self, m: &Media, area: R) -> f64 {
        let own = self.photo.facts.get(&m.path).and_then(|f| f.size).map_or(0.0, |(w, h)| w.max(h) as f64 / area.w.min(area.h));
        match m.kind {
            Kind::Photo => (own * 2.0).clamp(4.0, 24.0),
            Kind::Pdf => 5.0,
            _ => 1.0,
        }
    }

    /// Width by height of what can be had of a picture so far.
    fn aspect(&mut self, m: &Media) -> Option<f64> {
        if let Some((w, h)) = self.photo.facts.get(&m.path).and_then(|f| f.size) {
            return Some(w as f64 / h.max(1) as f64);
        }
        if let Some((w, h)) = self.photo.film.as_ref().filter(|_| self.photo.current().is_some_and(|c| c.path == m.path)).and_then(|f| f.size()) {
            return Some(w as f64 / h as f64);
        }
        if m.kind == Kind::Video && self.assets.missing(&picture(m)) {
            return Some(16.0 / 9.0);
        }
        let thumb = ImgSrc::Thumb(m.path.clone());
        let src = if self.assets.missing(&thumb) { picture(m) } else { thumb };
        self.assets.image(&src, 256.0).map(|(i, _)| i.w as f64 / i.h as f64)
    }

    /// A file as a whole in the middle of an area.
    fn poster(&mut self, g: &mut Gfx, m: &Media, area: &R, alpha: f64) {
        let Some(aspect) = self.aspect(m) else { return self.stand_in(g, m, area, alpha) };
        let turned = if self.photo.mark(&m.path).turn % 2 == 1 { 1.0 / aspect } else { aspect };
        let r = if m.kind == Kind::Pdf { R::centered(area.center(), self.page_width(*area), self.page_width(*area) / turned) } else { area.fit(turned) };
        self.poster_at(g, m, r, alpha);
    }

    /// Draws a picture into this place, turned as the user wants it. A small version stands in while a large one loads.
    fn poster_at(&mut self, g: &mut Gfx, m: &Media, r: R, alpha: f64) -> bool {
        let turn = self.photo.mark(&m.path).turn;
        let left = if self.photo.current().is_some_and(|c| c.path == m.path) { self.photo.turn.x } else { 0.0 };
        let px = r.w.max(r.h);
        let thumb = ImgSrc::Thumb(m.path.clone());
        let large = picture(m);
        let ready = self.assets.image(&large, px).is_some_and(|i| i.1 >= 1.0);
        let (mut drawn, radius) = (false, 3.0 * self.ui());
        for src in [&thumb, &large] {
            if *src == thumb && ready && large != thumb {
                continue;
            }
            let Some((img, fade)) = self.assets.image(src, if *src == thumb { px.min(512.0) } else { px }) else { continue };
            let own = if turn % 2 == 1 { R::centered(r.center(), r.h, r.w) } else { r };
            // Half way round it has to be smaller to fit.
            let mid = (left.to_radians().sin().abs() * (1.0 - r.w.min(r.h) / r.w.max(r.h).max(1.0)) * 0.6).clamp(0.0, 1.0);
            let (own, angle) = (own.scaled(1.0 - mid), turn as f64 * 90.0 + left);
            g.turned(r.center(), angle, |g| g.draw_image(img, &own, radius, fade * alpha as f32));
            drawn = true;
        }
        drawn
    }

    /// What there is to say about a file that cannot be drawn, or not yet.
    fn stand_in(&mut self, g: &mut Gfx, m: &Media, area: &R, alpha: f64) {
        let (s, t, c) = (self.ui(), self.theme_now(), area.center());
        if !self.assets.missing(&picture(m)) {
            return self.nothing(g, "Loading…", alpha * 0.8);
        }
        if let Some((img, fade)) = self.assets.image(&ImgSrc::Icon(m.path.clone()), 96.0 * s) {
            g.draw_image(img, &R::centered(V2 { x: c.x, y: c.y - 60.0 * s }, 96.0 * s, 96.0 * s), 0.0, fade * alpha as f32);
        }
        g.text(m.name(), Font::Bold, 18.0 * s, c.x, c.y + 10.0 * s, area.w * 0.8, Align::Center, a(t.text, alpha));
        let r = R::centered(V2 { x: c.x, y: c.y + 66.0 * s }, 150.0 * s, 42.0 * s);
        g.fill(&r, 21.0 * s, a(t.accent, 0.95 * alpha));
        g.text("Open", Font::Bold, 15.0 * s, r.center().x, r.center().y - 10.2 * s, r.w, Align::Center, a(t.bg, alpha));
        self.photo.open_button = (alpha > 0.5).then_some(r);
    }

    pub(super) fn nothing(&mut self, g: &mut Gfx, text: &str, alpha: f64) {
        let (s, c) = (self.ui(), self.vp.center());
        g.text(text, Font::Body, 16.0 * s, c.x, c.y - 11.0 * s, self.vp.w * 0.8, Align::Center, a(self.theme_now().muted, alpha));
    }

    fn draw_pages(&mut self, g: &mut Gfx, m: &Media, dx: f64, dy: f64, alpha: f64) {
        let (s, t, all) = (self.ui(), self.theme_now(), self.photo.stage.rect());
        let Some(pages) = self.photo.pages.get(&m.path) else { return };
        let k = self.photo.stage.zoom();
        let mut y = all.y + PAGE_GAP * s * k + dy;
        for (i, p) in pages.iter().enumerate() {
            let h = all.w * p.1 as f64 / p.0 as f64;
            let r = R::new(all.x + dx, y, all.w, h);
            y += h + PAGE_GAP * s * k;
            if y < self.vp.y - self.vp.h {
                continue;
            }
            // The next one is asked for before it is seen.
            if r.y > self.vp.bottom() + self.vp.h * 0.5 {
                break;
            }
            let img = self.assets.image(&ImgSrc::Page(m.path.clone(), i as u32), r.w.max(r.h));
            if r.intersects(&self.vp) {
                g.fill(&r, 2.0 * s, a([1.0, 1.0, 1.0, 1.0], alpha));
                if let Some((img, fade)) = img {
                    g.draw_image(img, &r, 2.0 * s, fade * alpha as f32);
                }
                g.stroke(&r, 2.0 * s, s, a(t.border, 0.5 * alpha));
            }
        }
    }

    /// The page in the middle of the screen, from 1, and how many there are.
    pub(super) fn page_now(&self) -> Option<(usize, usize)> {
        let pages = self.photo.pages.get(&self.photo.current()?.path).filter(|p| !p.is_empty())?;
        let (all, gap) = (self.photo.stage.rect(), PAGE_GAP * self.ui() * self.photo.stage.zoom());
        let (mut y, mid) = (all.y + gap, self.photo_area().center().y);
        let n = pages.iter().take_while(|p| {
            y += all.w * p.1 as f64 / p.0 as f64 + gap;
            y < mid
        });
        Some(((n.count() + 1).min(pages.len()), pages.len()))
    }

    /// Puts the top of a page, counted from 1, at the top of the view.
    pub(super) fn go_to_page(&mut self, n: usize) {
        let Some(pages) = self.photo.current().and_then(|m| self.photo.pages.get(&m.path)).filter(|p| !p.is_empty()) else { return };
        let (all, gap) = (self.photo.stage.rect(), PAGE_GAP * self.ui() * self.photo.stage.zoom());
        let above: f64 = pages.iter().take(n.clamp(1, pages.len()) - 1).map(|p| all.w * p.1 as f64 / p.0 as f64 + gap).sum();
        let room = all.h - self.photo_area().h;
        if room > 0.0 {
            self.photo.stage.seek(above / room);
        }
    }
}
