//! The controls of the viewer: title and buttons on top, the film strip below, and what is known about a file.
use orbit_core::gallery::{moment, month};
use orbit_core::{smooth, R, V2};

use super::PhotoAct;
use crate::data::album::{Filter, Kind};
use crate::sys::gfx::{Align, Font, Gfx};
use crate::ui::a;
use crate::ui::cards::Hit;
use crate::ui::hud::Action;
use crate::ui::map::Map;

/// Size of a picture in the film strip, in logical pixels, and the space from one to the next.
const FILM: f64 = 56.0;
const STEP: f64 = 62.0;

struct Tool {
    glyph: &'static str,
    label: &'static str,
    act: PhotoAct,
    on: bool,
}

fn tool(glyph: &'static str, label: &'static str, act: PhotoAct, on: bool) -> Tool {
    Tool { glyph, label, act, on }
}

impl Map {
    pub(super) fn draw_controls(&mut self, g: &mut Gfx, k: f64) {
        let gk = self.photo.grid_k.x.clamp(0.0, 1.0);
        if gk > 0.5 {
            return self.draw_library_bar(g, k * smooth(0.5, 1.0, gk));
        }
        let c = k * self.photo.chrome.x.clamp(0.0, 1.0) * (1.0 - smooth(0.0, 0.5, gk));
        if c > 0.01 {
            // Over what goes beyond its area the controls need a ground of their own.
            let (s, t, vp) = (self.ui(), self.theme_now(), self.vp);
            let under = if self.photo.stage.close() || self.photo.stage.long() { 1.0 } else { self.photo.bare_k.x.clamp(0.0, 1.0) };
            for band in [R::new(0.0, 0.0, vp.w, 62.0 * s), R::new(0.0, vp.h - 92.0 * s, vp.w, 92.0 * s)] {
                g.fill(&band, 0.0, a([t.bg[0] * 0.5, t.bg[1] * 0.5, t.bg[2] * 0.5, 1.0], 0.93 * under * c));
            }
            self.draw_title(g, c);
            self.draw_sides(g, c);
            self.draw_strip(g, c);
            self.draw_page_number(g, c);
            if self.is_video() {
                self.draw_film_bar(g, c);
            }
        }
        let info = self.photo.info_k.x.clamp(0.0, 1.0) * k;
        if info > 0.01 {
            self.draw_info(g, info);
        }
    }

    /// Buttons from right to left. Returns where they begin.
    fn draw_tools(&mut self, g: &mut Gfx, tools: Vec<Tool>, alpha: f64) -> f64 {
        let (s, t) = (self.ui(), self.theme_now());
        let size = 42.0 * s;
        let mut x = self.vp.w - 12.0 * s;
        for (i, tool) in tools.into_iter().enumerate() {
            x -= size + if i == 1 { 14.0 * s } else { 2.0 * s };
            let r = R::new(x, 10.0 * s, size, size);
            let hover = r.contains(self.pointer);
            if hover || tool.on {
                g.fill(&r, 10.0 * s, a(if tool.on { t.accent } else { t.text }, if tool.on { 0.24 } else { 0.12 } * alpha));
            }
            let ink = if tool.act == PhotoAct::Star && tool.on { t.warn } else if tool.on { t.accent } else { t.text };
            let px = 17.0 * s;
            g.text(tool.glyph, Font::Icon, px, r.center().x, r.center().y - px * 0.5, size, Align::Center, a(ink, alpha));
            if hover {
                let w = g.text_width(tool.label, Font::Body, 12.5 * s) + 20.0 * s;
                let cx = r.center().x.min(self.vp.w - w / 2.0 - 8.0 * s);
                let tip = R::centered(V2 { x: cx, y: r.bottom() + 20.0 * s }, w, 26.0 * s);
                g.fill(&tip, 7.0 * s, a(t.card_hi, 0.97 * alpha));
                g.text(tool.label, Font::Body, 12.5 * s, cx, tip.y + 4.5 * s, w, Align::Center, a(t.text, alpha));
            }
            self.photo_hit(r, tool.act, alpha);
        }
        x
    }

    pub(super) fn photo_hit(&mut self, rect: R, act: PhotoAct, alpha: f64) {
        if self.photo.open && alpha > 0.4 {
            self.hud_hits.push(Hit { rect, act: Action::Photo(act), thing: None });
        }
    }

    fn draw_title(&mut self, g: &mut Gfx, alpha: f64) {
        let (s, t) = (self.ui(), self.theme_now());
        let Some(m) = self.photo.current().cloned() else { return };
        let photos = self.photo.count(Filter::Photos);
        let star = self.photo.mark(&m.path).star;
        let playing = self.photo.next_slide.is_some();
        let mut tools = vec![
            tool("\u{E711}", "Close  Esc", PhotoAct::Close, false),
            tool("\u{E8A7}", "Open in its app  Enter", PhotoAct::OpenExternal, false),
            tool("\u{E946}", "About this file  I", PhotoAct::Info, self.photo.info),
        ];
        if photos > 1 {
            tools.push(tool(if playing { "\u{E769}" } else { "\u{E786}" }, "Slideshow  Space", PhotoAct::Slideshow, playing));
        }
        if m.kind == Kind::Photo {
            tools.push(tool("\u{E7AD}", "Turn, only here  R", PhotoAct::Turn, false));
        }
        tools.push(tool(if star { "\u{E735}" } else { "\u{E734}" }, "Favourite  F", PhotoAct::Star, star));
        tools.push(tool("\u{E8A9}", "All files  G", PhotoAct::Library, false));
        let left = self.draw_tools(g, tools, alpha);

        let (x, room) = (22.0 * s, left - 42.0 * s);
        g.text(m.name(), Font::Bold, 15.5 * s, x, 12.0 * s, room, Align::Left, a(t.text, alpha));
        let mut note = format!("{} of {}", self.photo.index + 1, self.photo.items.len());
        if m.at > 0 {
            note = format!("{note}  ·  {}", moment(m.at));
        }
        g.text(&note, Font::Body, 13.0 * s, x, 34.0 * s, room, Align::Left, a(t.text2, alpha));
    }

    /// Large targets at both sides, only where there is something to go to.
    fn draw_sides(&mut self, g: &mut Gfx, alpha: f64) {
        let (s, t, area) = (self.ui(), self.theme_now(), self.photo_area());
        let (i, n) = (self.photo.index, self.photo.items.len());
        let size = 48.0 * s;
        let sides = [(i > 0, area.x + 14.0 * s, "\u{E76B}", PhotoAct::Prev), (i + 1 < n, area.right() - 14.0 * s - size, "\u{E76C}", PhotoAct::Next)];
        for (there, x, glyph, act) in sides {
            if !there {
                continue;
            }
            let r = R::new(x, area.center().y - size / 2.0, size, size);
            let hover = r.contains(self.pointer);
            g.fill(&r, size / 2.0, a(t.card, if hover { 0.95 } else { 0.55 } * alpha));
            let px = 17.0 * s;
            g.text(glyph, Font::Icon, px, r.center().x, r.center().y - px * 0.5, size, Align::Center, a(if hover { t.accent } else { t.text }, alpha));
            self.photo_hit(r, act, alpha);
        }
    }

    pub(super) fn strip_rect(&self) -> R {
        R::new(0.0, self.vp.h - 92.0 * self.ui(), self.vp.w, 92.0 * self.ui())
    }

    /// Pixels from one picture of the strip to the next.
    pub(super) fn strip_step(&self) -> f64 {
        STEP * self.ui()
    }

    fn draw_strip(&mut self, g: &mut Gfx, alpha: f64) {
        let n = self.photo.items.len();
        if n < 2 {
            return;
        }
        let (s, t, r) = (self.ui(), self.theme_now(), self.strip_rect());
        let (step, at, mid) = (self.strip_step(), self.photo.strip.x, r.center());
        // Nothing beside it may be taken for the picture.
        self.photo_hit(r, PhotoAct::Body, alpha);
        let reach = (r.w / 2.0 / step).ceil() + 1.0;
        let from = (at - reach).max(0.0) as usize;
        let to = ((at + reach).max(0.0) as usize).min(n - 1);
        for i in from..=to {
            let d = i as f64 - at;
            // The one in the middle is larger, and the others make room for it.
            let near = (1.0 - d.abs()).clamp(0.0, 1.0);
            let size = FILM * s * (1.0 + 0.24 * near);
            let push = d.clamp(-1.0, 1.0) * 10.0 * s;
            let c = R::centered(V2 { x: mid.x + d * step + push, y: mid.y - 2.0 * s }, size, size);
            let Some(m) = self.photo.items.get(i).cloned() else { continue };
            let edge = smooth(r.w / 2.0, r.w / 2.0 - 160.0 * s, (c.center().x - mid.x).abs());
            let lit = if c.contains(self.pointer) { 1.0 } else { 0.62 + 0.38 * near };
            self.thumbnail(g, &m, &c, 7.0 * s, alpha * edge.max(0.15) * lit);
            if i == self.photo.index {
                g.stroke(&c.inset(-3.0 * s), 9.0 * s, 2.2 * s, a(t.accent, alpha));
            }
            self.photo_hit(c.inset(-3.0 * s), PhotoAct::Show(i), alpha);
        }
        if self.photo.on_strip() {
            if let Some(m) = self.photo.current().filter(|m| m.at > 0) {
                let text = month(m.at);
                self.bubble(g, &text, V2 { x: mid.x, y: r.y - 14.0 * s }, Align::Center, alpha);
            }
        }
    }

    fn draw_page_number(&mut self, g: &mut Gfx, alpha: f64) {
        if self.photo.on_strip() {
            return;
        }
        if let Some((now, all)) = self.page_now().filter(|p| p.1 > 1) {
            let at = V2 { x: self.photo_area().center().x, y: self.strip_rect().y - 14.0 * self.ui() };
            self.bubble(g, &format!("Page {now} of {all}"), at, Align::Center, alpha);
            self.photo_hit(R::centered(at, 150.0 * self.ui(), 38.0 * self.ui()), PhotoAct::AskPage, alpha);
        }
    }

    fn draw_info(&mut self, g: &mut Gfx, alpha: f64) {
        let (s, t, vp) = (self.ui(), self.theme_now(), self.vp);
        let Some(m) = self.photo.current().cloned() else { return };
        let mut rows = vec![("Name", m.name().to_string())];
        rows.extend(self.photo.facts.get(&m.path).map(|f| f.rows.clone()).unwrap_or_default());
        let (w, line) = (316.0 * s, 52.0 * s);
        let r = R::new(vp.w - (w + 14.0 * s) * alpha, 66.0 * s, w, rows.len() as f64 * line + 26.0 * s);
        g.fill(&r, 14.0 * s, a(t.card, 0.97 * alpha));
        g.stroke(&r, 14.0 * s, s, a(t.border, 0.7 * alpha));
        self.photo_hit(r, PhotoAct::Body, alpha);
        for (i, (name, value)) in rows.iter().enumerate() {
            let y = r.y + 16.0 * s + i as f64 * line;
            g.text(name, Font::Body, 12.0 * s, r.x + 18.0 * s, y, w, Align::Left, a(t.muted, alpha));
            g.text(value, Font::Body, 14.5 * s, r.x + 18.0 * s, y + 16.0 * s, w - 36.0 * s, Align::Left, a(t.text, alpha));
        }
    }

    fn draw_library_bar(&mut self, g: &mut Gfx, alpha: f64) {
        let (s, t) = (self.ui(), self.theme_now());
        let mut tools = vec![tool("\u{E711}", "Close  Esc", PhotoAct::Close, false)];
        if self.photo.count(Filter::Photos) > 1 {
            tools.push(tool("\u{E786}", "Slideshow  Space", PhotoAct::Slideshow, false));
        }
        let left = self.draw_tools(g, tools, alpha);
        // Filters that would show nothing are left out, but favourites say how to get some.
        let filters: Vec<_> = Filter::ALL
            .into_iter()
            .map(|f| (f, self.photo.count(f)))
            .filter(|&(f, n)| n > 0 || matches!(f, Filter::All | Filter::Stars) || f == self.photo.filter)
            .collect();
        let px = 13.5 * s;
        let widths: Vec<f64> = filters.iter().map(|f| g.text_width(f.0.label(), Font::Body, px) + 30.0 * s).collect();
        let all = widths.iter().sum::<f64>() + 6.0 * s * (widths.len() as f64 - 1.0);
        let (mut x, y) = if self.narrow() { (22.0 * s, 72.0 * s) } else { (((self.vp.w - all) / 2.0).max(320.0 * s), 15.0 * s) };
        let room = if self.narrow() { left - 40.0 * s } else { x - 42.0 * s };
        let (name, note) = self.library_title();
        g.text(&name, Font::Bold, 18.0 * s, 22.0 * s, 10.0 * s, room, Align::Left, a(t.text, alpha));
        g.text(&note, Font::Body, 13.0 * s, 22.0 * s, 36.0 * s, room, Align::Left, a(t.text2, alpha));
        for ((f, _), w) in filters.into_iter().zip(widths) {
            let r = R::new(x, y, w, 34.0 * s);
            let (on, hover) = (f == self.photo.filter, r.contains(self.pointer));
            g.fill(&r, 17.0 * s, if on { a(t.accent, 0.95 * alpha) } else { a(t.card_hi, if hover { 0.95 } else { 0.6 } * alpha) });
            g.text(f.label(), Font::Body, px, r.center().x, r.center().y - px * 0.68, w, Align::Center, a(if on { t.bg } else { t.text }, alpha));
            self.photo_hit(r, PhotoAct::Filter(f), alpha);
            x += w + 6.0 * s;
        }
    }
}
