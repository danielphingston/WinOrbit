//! The folder as a grid by month, and scrolling it.
use orbit_core::gallery::{month, Grid};
use orbit_core::{lerp, R, V2};

use super::PhotoAct;
use crate::data::album::{Filter, Kind, Media};
use crate::data::loader::ImgSrc;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::ui::cards::Hit;
use crate::ui::hud::Action;
use crate::ui::map::Map;
use crate::ui::{a, plural};

/// Side of the grid, and the width of the rail at its right, in logical pixels.
const SIDE: f64 = 28.0;
pub(super) const RAIL: f64 = 30.0;

/// Scrolls with inertia, and gives a little at its ends.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Scroll {
    pub y: f64,
    v: f64,
    pub max: f64,
    held: bool,
    goal: Option<f64>,
    /// Go to where the current picture is, once that is known.
    pub show_current: bool,
}

impl Scroll {
    pub fn drag(&mut self, dy: f64, dt: f64) {
        let beyond = self.y < 0.0 && dy < 0.0 || self.y > self.max && dy > 0.0;
        self.y += if beyond { dy * 0.35 } else { dy };
        self.v = lerp(self.v, dy / dt.max(1e-3), 1.0 - (-dt / 0.04).exp());
        (self.held, self.goal) = (true, None);
    }

    pub fn let_go(&mut self, rest: f64) {
        self.held = false;
        if rest > 0.08 {
            self.v = 0.0;
        }
    }

    pub fn to(&mut self, y: f64) {
        (self.goal, self.v) = (Some(y.clamp(0.0, self.max)), 0.0);
    }

    pub fn by(&mut self, dy: f64) {
        self.to(self.goal.unwrap_or(self.y) + dy);
    }

    pub fn put(&mut self, y: f64) {
        (self.y, self.v, self.goal) = (y.clamp(0.0, self.max), 0.0, None);
    }

    pub fn step(&mut self, dt: f64) -> bool {
        if self.held {
            return true;
        }
        let inside = self.y.clamp(0.0, self.max);
        let to = self.goal.or((inside != self.y).then_some(inside));
        if let Some(to) = to {
            self.y = lerp(self.y, to, 1.0 - (-dt * 15.0).exp());
            if (self.y - to).abs() < 0.4 {
                (self.y, self.goal) = (to, None);
            }
            self.v = 0.0;
            return true;
        }
        self.y += self.v * dt;
        self.v *= (-3.2 * dt).exp();
        if self.v.abs() < 8.0 {
            self.v = 0.0;
        }
        self.v != 0.0
    }
}

impl Map {
    /// Below the title and the filters, which need a line of their own on narrow screens.
    pub(super) fn library_rect(&self) -> R {
        let (s, vp) = (self.ui(), self.vp);
        let top = if self.narrow() { 122.0 } else { 72.0 } * s;
        R::new(SIDE * s, top, vp.w - (SIDE + RAIL + 8.0) * s, vp.h - top)
    }

    pub(super) fn narrow(&self) -> bool {
        self.vp.w < 1000.0 * self.ui()
    }

    /// The grid as it is now. Also keeps the scrolling within it.
    pub(super) fn grid(&mut self) -> Grid {
        let (r, s) = (self.library_rect(), self.ui());
        let v = &mut self.photo;
        let grid = Grid::new(&v.groups, r.w, v.cell.max(80.0) * s, 6.0 * s, 48.0 * s);
        v.scroll.max = (grid.height + 20.0 * s - r.h).max(0.0);
        if std::mem::take(&mut v.scroll.show_current) && !v.items.is_empty() {
            let c = grid.cell(&v.groups, v.index);
            v.scroll.put(c.center().y - r.h / 2.0);
        }
        grid
    }

    pub(super) fn on_screen_cell(&self, grid: &Grid, i: usize) -> R {
        let (r, c) = (self.library_rect(), grid.cell(&self.photo.groups, i));
        R { x: r.x + c.x, y: r.y + c.y - self.photo.scroll.y, ..c }
    }

    /// Moves the highlight in the grid and keeps it in sight.
    pub fn step_grid(&mut self, dx: i32, dy: i32) {
        let grid = self.grid();
        let (v, n) = (&self.photo, self.photo.items.len());
        if n == 0 {
            return;
        }
        let to = if dy != 0 { grid.beside(&v.groups, v.index, dy > 0) } else { (v.index as i32 + dx).clamp(0, n as i32 - 1) as usize };
        self.photo.jump(to);
        self.reveal(&grid);
    }

    fn reveal(&mut self, grid: &Grid) {
        let (r, c) = (self.library_rect(), grid.cell(&self.photo.groups, self.photo.index));
        let (y, room) = (self.photo.scroll.y, 60.0 * self.ui());
        if c.y - room < y {
            self.photo.scroll.to(c.y - room);
        } else if c.bottom() + 20.0 * self.ui() > y + r.h {
            self.photo.scroll.to(c.bottom() + 20.0 * self.ui() - r.h);
        }
    }

    /// Larger or smaller pictures in the grid, with the same ones in the middle.
    pub fn zoom_grid(&mut self, k: f64) {
        let mid = {
            let (grid, r) = (self.grid(), self.library_rect());
            let at = self.photo.scroll.y + r.h / 2.0;
            (0..self.photo.items.len()).find(|&i| grid.cell(&self.photo.groups, i).bottom() >= at)
        };
        self.photo.cell = (self.photo.cell * k).clamp(90.0, 420.0);
        let (grid, r) = (self.grid(), self.library_rect());
        if let Some(i) = mid {
            let c = grid.cell(&self.photo.groups, i);
            self.photo.scroll.put(c.center().y - r.h / 2.0);
        }
    }

    pub(super) fn draw_library(&mut self, g: &mut Gfx, grid: &Grid, alpha: f64) {
        let (s, t, r) = (self.ui(), self.theme_now(), self.library_rect());
        if self.photo.items.is_empty() {
            let what = match self.photo.filter {
                Filter::All => "Nothing in this folder can be shown here".into(),
                Filter::Stars => "No favourites yet. Press F or the star on a picture".into(),
                f => format!("No {} in this folder", f.label().to_lowercase()),
            };
            return self.nothing(g, &what, alpha);
        }
        let y = self.photo.scroll.y;
        g.push_clip(&R::new(0.0, r.y, self.vp.w, r.h));
        for i in grid.seen(y, y + r.h) {
            let Some(group) = self.photo.groups.get(i).cloned() else { continue };
            let ty = r.y + grid.top(i) - y + 14.0 * s;
            let w = g.text(&group.title, Font::Bold, 17.0 * s, r.x, ty, r.w * 0.6, Align::Left, a(t.text, alpha));
            g.text(&group.len.to_string(), Font::Body, 14.0 * s, r.x + w + 10.0 * s, ty + 2.5 * s, 90.0 * s, Align::Left, a(t.muted, alpha));
            for n in group.first..group.first + group.len {
                let c = self.on_screen_cell(grid, n);
                if c.bottom() < r.y {
                    continue;
                }
                if c.y > r.bottom() {
                    break;
                }
                self.draw_cell(g, n, c, alpha);
            }
        }
        g.pop_clip();
        self.draw_rail(g, grid, alpha);
    }

    fn draw_cell(&mut self, g: &mut Gfx, n: usize, c: R, alpha: f64) {
        let Some(m) = self.photo.items.get(n).cloned() else { return };
        let (s, t, flying) = (self.ui(), self.theme_now(), self.photo.grid_k.x < 0.995);
        let here = n == self.photo.index;
        // The current one is on its way here.
        if !(here && flying) {
            self.thumbnail(g, &m, &c, 6.0 * s, alpha);
        }
        let hover = c.contains(self.pointer) && self.pointer.y > self.library_rect().y;
        if here || hover {
            g.stroke(&c.inset(-2.0 * s), 8.0 * s, if here { 2.5 } else { 1.5 } * s, a(t.accent, if here { alpha } else { 0.7 * alpha }));
        }
        if self.photo.open && !flying {
            self.hud_hits.push(Hit { rect: c, act: Action::Photo(PhotoAct::Show(n)), thing: None });
        }
    }

    /// A square with a file in it: the picture, or an icon and the name.
    pub(super) fn thumbnail(&mut self, g: &mut Gfx, m: &Media, c: &R, radius: f64, alpha: f64) {
        let (s, t) = (self.ui(), self.theme_now());
        g.fill(c, radius, a(t.card, 0.7 * alpha));
        let thumb = ImgSrc::Thumb(m.path.clone());
        let mark = self.photo.mark(&m.path);
        let plain = matches!(m.kind, Kind::Text | Kind::Other) || self.assets.missing(&thumb);
        if !plain {
            if let Some((img, fade)) = self.assets.image(&thumb, c.w.max(c.h) * 1.3) {
                let fade = fade * alpha as f32;
                if mark.turn == 0 {
                    g.draw_image(img, c, radius, fade);
                } else {
                    g.turned(c.center(), mark.turn as f64 * 90.0, |g| g.draw_image(img, c, radius, fade));
                }
            }
        } else if let Some((img, fade)) = self.assets.image(&ImgSrc::Icon(m.path.clone()), c.w * 0.4) {
            let up = if c.w > 100.0 * s { c.h * 0.08 } else { 0.0 };
            let at = R::centered(V2 { x: c.center().x, y: c.center().y - up }, c.w * 0.4, c.w * 0.4);
            g.draw_image(img, &at, 0.0, fade * alpha as f32);
        }
        if c.w > 100.0 * s && m.kind.is_document() {
            let band = R::new(c.x, c.bottom() - 28.0 * s, c.w, 28.0 * s);
            g.fill(&band, radius, a(t.bg, 0.72 * alpha));
            g.text(m.name(), Font::Body, 12.5 * s, band.center().x, band.y + 5.5 * s, c.w - 14.0 * s, Align::Center, a(t.text, alpha));
        }
        let px = (c.w * 0.13).clamp(11.0 * s, 20.0 * s);
        let badge = |g: &mut Gfx, x: f64, y: f64, ch: &str, ink| {
            g.disc(V2 { x, y }, px * 0.85, a(t.bg, 0.66 * alpha));
            g.text(ch, Font::Icon, px * 0.9, x, y - px * 0.45, px * 3.0, Align::Center, a(ink, alpha));
        };
        if m.kind == Kind::Video {
            badge(g, c.x + px * 1.2, c.y + px * 1.2, "\u{E768}", t.text);
        }
        if mark.star {
            badge(g, c.right() - px * 1.2, c.y + px * 1.2, "\u{E735}", t.warn);
        }
    }

    /// Where the rail on the right is, and the handle on it.
    pub(super) fn rail(&self) -> Option<(R, R)> {
        let (r, s, v) = (self.library_rect(), self.ui(), &self.photo.scroll);
        if v.max <= 0.0 {
            return None;
        }
        let track = R::new(self.vp.w - RAIL * s, r.y + 8.0 * s, RAIL * s, r.h - 16.0 * s);
        let h = (track.h * r.h / (r.h + v.max)).max(44.0 * s);
        let y = track.y + (track.h - h) * (v.y / v.max).clamp(0.0, 1.0);
        Some((track, R::new(track.x, y, track.w, h)))
    }

    fn draw_rail(&mut self, g: &mut Gfx, grid: &Grid, alpha: f64) {
        let Some((track, h)) = self.rail() else { return };
        let (s, t) = (self.ui(), self.theme_now());
        let held = self.photo.on_rail();
        let wide = if held || track.contains(self.pointer) { 8.0 } else { 4.0 } * s;
        let bar = R::new(h.right() - 8.0 * s - wide, h.y, wide, h.h);
        g.fill(&bar, wide / 2.0, a(if held { t.accent } else { t.muted }, 0.8 * alpha));
        if held {
            // Which month one has come to.
            let y = self.photo.scroll.y + self.library_rect().h * 0.3;
            let Some(group) = self.photo.groups.get(grid.seen(y, y + 1.0).start) else { return };
            self.bubble(g, &group.title, V2 { x: track.x - 14.0 * s, y: h.center().y }, Align::Right, alpha);
        }
    }

    /// A short text on a rounded ground.
    pub(super) fn bubble(&self, g: &mut Gfx, text: &str, at: V2, align: Align, alpha: f64) {
        let (s, t) = (self.ui(), self.theme_now());
        let w = g.text_width(text, Font::Bold, 14.0 * s) + 28.0 * s;
        let x = match align {
            Align::Left => at.x,
            Align::Center => at.x - w / 2.0,
            Align::Right => at.x - w,
        };
        let r = R::new(x, at.y - 17.0 * s, w, 34.0 * s);
        g.fill(&r, 17.0 * s, a(t.card_hi, 0.96 * alpha));
        g.stroke(&r, 17.0 * s, s, a(t.border, 0.7 * alpha));
        g.text(text, Font::Bold, 14.0 * s, r.center().x, r.center().y - 9.5 * s, w, Align::Center, a(t.text, alpha));
    }

    pub(super) fn library_title(&self) -> (String, String) {
        let v = &self.photo;
        let name = v.dir.trim_end_matches('\\').rsplit('\\').next().unwrap_or("").to_string();
        let mut note = plural(v.items.len(), "file");
        if let (Some(new), Some(old)) = (v.items.first(), v.items.last()) {
            let (a, b) = (month(old.at), month(new.at));
            note = if a == b { format!("{note} · {a}") } else { format!("{note} · {a} – {b}") };
        }
        (name, note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rest(s: &mut Scroll) {
        let mut n = 0;
        while s.step(0.01) {
            n += 1;
            assert!(n < 2000);
        }
    }

    #[test]
    fn a_flung_list_ends_within_its_ends() {
        let mut s = Scroll { max: 1000.0, ..Default::default() };
        for _ in 0..10 {
            s.drag(40.0, 0.01);
        }
        s.let_go(0.0);
        rest(&mut s);
        assert_eq!(s.y, 1000.0);
        s.drag(-1200.0, 0.01);
        assert!(s.y < 0.0);
        s.let_go(1.0);
        rest(&mut s);
        assert_eq!(s.y, 0.0);
        s.by(300.0);
        s.by(300.0);
        rest(&mut s);
        assert_eq!(s.y, 600.0);
    }
}
