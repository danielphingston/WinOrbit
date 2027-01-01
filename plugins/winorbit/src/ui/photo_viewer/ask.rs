//! Going to a page of a document by its number.
use orbit_core::{R, V2};

use super::{PhotoAct, PhotoViewer};
use crate::data::album::Kind;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::ui::a;
use crate::ui::map::Map;

impl PhotoViewer {
    /// The number is being typed.
    pub fn asks(&self) -> bool {
        self.page.is_some()
    }

    pub fn ask_page(&mut self) {
        self.pause();
        self.page = Some(String::new());
    }

    pub fn no_page(&mut self) {
        self.page = None;
    }

    /// Takes a letter. A digit over a document is the beginning of a number. False if it means nothing here.
    pub fn typed(&mut self, c: char) -> bool {
        let pages = self.current().filter(|m| m.kind == Kind::Pdf).and_then(|m| self.pages.get(&m.path)).map_or(0, |p| p.len());
        if !self.asks() && !self.grid && pages > 1 && matches!(c, '1'..='9') {
            self.ask_page();
        }
        match &mut self.page {
            Some(text) if c.is_ascii_digit() && text.len() < 6 => text.push(c),
            _ => return false,
        }
        true
    }

    pub fn erase(&mut self) {
        if let Some(t) = &mut self.page {
            t.pop();
        }
    }
}

impl Map {
    pub fn answer_page(&mut self) {
        if let Some(n) = self.photo.page.take().and_then(|t| t.parse().ok()) {
            self.go_to_page(n);
        }
    }

    pub(super) fn draw_question(&mut self, g: &mut Gfx, alpha: f64) {
        let (Some(text), Some((_, all))) = (self.photo.page.clone(), self.page_now()) else { return };
        let (s, t, vp) = (self.ui(), self.theme_now(), self.vp);
        g.fill(&vp, 0.0, a([0.0, 0.0, 0.0, 1.0], 0.45 * alpha));
        self.photo_hit(vp, PhotoAct::NoPage, alpha);
        let (w, h) = ((vp.w - 32.0 * s).min(340.0 * s), 164.0 * s);
        // The keyboard on the screen takes the lower half.
        let y = if self.touch { vp.h * 0.08 } else { (vp.h - h) / 2.0 };
        let r = R::new((vp.w - w) / 2.0, y, w, h);
        g.fill(&r, 16.0 * s, a(t.card_hi, 0.98 * alpha));
        g.stroke(&r, 16.0 * s, s, a(t.border, 0.8 * alpha));
        self.photo_hit(r, PhotoAct::AskPage, alpha);
        let title = format!("Go to page (1 to {all})");
        g.text(&title, Font::Bold, 16.0 * s, r.x + 20.0 * s, r.y + 15.0 * s, w - 40.0 * s, Align::Left, a(t.text, alpha));
        let field = R::new(r.x + 20.0 * s, r.y + 46.0 * s, w - 40.0 * s, 46.0 * s);
        g.fill(&field, 9.0 * s, a(t.bg, 0.8 * alpha));
        g.stroke(&field, 9.0 * s, 1.5 * s, a(t.accent, alpha));
        let px = 19.0 * s;
        let used = g.text(&text, Font::Body, px, field.x + 14.0 * s, field.center().y - px * 0.68, field.w - 30.0 * s, Align::Left, a(t.text, alpha));
        let x = field.x + 15.0 * s + used;
        g.bar(V2 { x, y: field.y + 11.0 * s }, V2 { x, y: field.bottom() - 11.0 * s }, 1.5 * s, a(t.accent, alpha));
        for (x, label, act) in [(204.0, "Cancel", PhotoAct::NoPage), (108.0, "Go", PhotoAct::GoToPage)] {
            let b = R::new(r.right() - x * s, r.bottom() - 54.0 * s, 88.0 * s, 40.0 * s);
            let (main, hover) = (act == PhotoAct::GoToPage, b.contains(self.pointer));
            g.fill(&b, 20.0 * s, if main { a(t.accent, 0.95 * alpha) } else { a(t.card, if hover { 1.0 } else { 0.7 } * alpha) });
            g.text(label, Font::Bold, 14.5 * s, b.center().x, b.center().y - 9.9 * s, b.w, Align::Center, a(if main { t.bg } else { t.text }, alpha));
            self.photo_hit(b, act, alpha);
        }
    }
}
