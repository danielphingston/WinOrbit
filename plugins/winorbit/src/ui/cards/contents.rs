//! What a plain card reveals inside: folder listings, file previews and the header summary.
use std::fmt::Write as _;
use std::sync::Arc;

use orbit_core::layout::grid;
use orbit_core::R;

use super::{Hit, Painter};
use crate::data::files::{self, Entry};
use crate::data::loader::ImgSrc;
use crate::data::text::BLOCK;
use crate::sys::gfx::{Align, Font};
use crate::ui::hud::Action;
use crate::ui::world::{Body, Spec, Thing};
use crate::ui::{ago, bytes, plural};

impl Painter<'_> {
    /// Header line of a card: the facts worth knowing before opening it.
    pub(super) fn summary(&mut self, spec: &Spec) -> String {
        let Thing::Folder(p) = &spec.thing else { return spec.sub.clone() };
        let Some((l, _)) = self.assets.dir(p) else { return spec.sub.clone() };
        if let Some(e) = &l.error {
            return e.clone();
        }
        let mut out = String::with_capacity(64);
        let sep = |s: &mut String| {
            if !s.is_empty() {
                s.push_str(" · ");
            }
        };
        if let Some(b) = &l.git_branch {
            let _ = write!(out, "⎇ {b}");
        }
        if let Some(e) = l.entries.first() {
            sep(&mut out);
            let _ = write!(out, "changed {}", ago(self.unix, e.modified));
        }
        if l.folders > 0 {
            sep(&mut out);
            out.push_str(&plural(l.folders, "folder"));
        }
        if l.files > 0 {
            sep(&mut out);
            let _ = write!(out, "{}, {}", plural(l.files, "file"), bytes(l.bytes));
        }
        if out.is_empty() { "empty".into() } else { out }
    }

    pub(super) fn folder(&mut self, body: R, path: &Arc<str>, alpha: f64) {
        let Some((l, fade)) = self.assets.dir(path) else { return };
        let more = (l.folders + l.files).saturating_sub(l.entries.len());
        let cells = grid(l.entries.len().max(6), body, 1.75, body.w * 0.014, body.w * 0.34);
        let before = self.alpha;
        self.alpha *= alpha * fade;
        for (e, r) in l.entries.iter().zip(cells) {
            if !r.intersects(&self.vp) {
                // Out of sight, but the arrow keys can go there.
                let thing = if e.is_dir { Thing::Folder(e.path.clone()) } else { Thing::File(e.path.clone()) };
                self.hits.push(Hit { rect: r, act: Action::Primary(thing.clone()), thing: Some(thing) });
                continue;
            }
            let spec = entry_spec(e, self.unix);
            self.card(r, &spec);
        }
        if more > 0 {
            let px = (body.w * 0.022).min(13.0 * self.s);
            let c = self.c(self.t.muted, 1.0);
            self.g.text(&format!("+{more} older"), Font::Body, px, body.right(), body.bottom() + px * 0.05, body.w, Align::Right, c);
        }
        self.alpha = before;
    }

    pub(super) fn file(&mut self, body: R, path: &Arc<str>, size: u64, alpha: f64) {
        if files::has_thumbnail(path) {
            if let Some((img, fade)) = self.assets.image(&ImgSrc::Thumb(path.clone()), body.w.max(body.h)) {
                let r = body.fit(img.w as f64 / img.h as f64);
                self.g.draw_image(img, &r, 4.0 * self.s, fade * (alpha * self.alpha) as f32);
                return;
            }
        }
        if files::is_text(path) && self.text(body, path, alpha) {
            return;
        }
        let rows = [("Size", bytes(size)), ("Location", path.rsplit_once('\\').map_or("", |p| p.0).to_string())];
        self.rows(&rows, body.inset(body.w * 0.02), (body.w * 0.045).min(16.0 * self.s), alpha);
    }

    /// The visible rows of a text file and its scroll bar. False if there is no text to show.
    fn text(&mut self, body: R, path: &Arc<str>, alpha: f64) -> bool {
        let (s, ink) = (self.s, |p: &Self, c, k| p.c(c, k * alpha));
        let (back, text, bar, grip) =
            (ink(self, self.t.bg, 0.6), ink(self, self.t.text2, 1.0), ink(self, self.t.border, 0.5), ink(self, self.t.accent, 0.7));
        let px = (body.w / 62.0).min(15.0 * s);
        let area = body.inset(px * 0.4);
        let (row, y0) = (self.g.text_height("0", Font::Mono, px), area.y + px * 0.4);
        let page = self.assets.text(path);
        (page.area, page.fit) = (area, ((area.bottom() - y0) / row).max(1.0));
        page.large = area.w > self.vp.w * 0.6 && page.fit > 4.0;
        page.bar = None;
        let Some(chunk) = &page.chunk else { return false };
        self.g.fill(&body, 6.0 * s, back);
        self.g.push_clip(&area);
        let top = page.row();
        for (i, block) in chunk.blocks.iter().enumerate().skip(top as usize / BLOCK) {
            let y = y0 + ((i * BLOCK) as f64 - top) * row;
            if y > area.bottom() {
                break;
            }
            self.g.text(block, Font::Mono, px, body.x + px, y, f64::from(1e6f32), Align::Left, text);
        }
        self.g.pop_clip();
        if page.large && page.overflows() {
            let (at, shown) = page.span();
            let track = R::new(area.right() - 16.0 * s, area.y, 16.0 * s, area.h);
            let h = (track.h * shown).max(30.0 * s);
            let y = track.y + (track.h - h) * (at / (1.0 - shown).max(1e-9)).clamp(0.0, 1.0);
            self.g.fill(&R::new(track.x + 5.0 * s, track.y, 6.0 * s, track.h), 3.0 * s, bar);
            self.g.fill(&R::new(track.x + 5.0 * s, y, 6.0 * s, h), 3.0 * s, grip);
            page.bar = Some(track);
        }
        true
    }
}

pub fn entry_spec(e: &Entry, now: i64) -> Spec {
    Spec {
        thing: if e.is_dir { Thing::Folder(e.path.clone()) } else { Thing::File(e.path.clone()) },
        title: e.name.clone(),
        sub: if e.is_dir { ago(now, e.modified) } else { format!("{} · {}", bytes(e.size), ago(now, e.modified)) },
        icon: Some(ImgSrc::Icon(e.path.clone())),
        body: if e.is_dir { Body::Folder } else { Body::File { size: e.size } },
        shelf: None,
    }
}
