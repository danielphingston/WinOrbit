//! What a plain card reveals inside: folder listings, file previews and the header summary.
use std::sync::Arc;

use orbit_core::layout::grid;
use orbit_core::R;

use super::Painter;
use crate::data::files::{self, Entry};
use crate::data::loader::ImgSrc;
use crate::sys::gfx::{Align, Font};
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
        let mut parts = vec![];
        if let Some(b) = &l.git_branch {
            parts.push(format!("⎇ {b}"));
        }
        if let Some(e) = l.entries.first() {
            parts.push(format!("changed {}", ago(self.unix, e.modified)));
        }
        if l.folders > 0 {
            parts.push(plural(l.folders, "folder"));
        }
        if l.files > 0 {
            parts.push(format!("{}, {}", plural(l.files, "file"), bytes(l.bytes)));
        }
        if parts.is_empty() { "empty".into() } else { parts.join(" · ") }
    }

    pub(super) fn folder(&mut self, body: R, path: &Arc<str>, alpha: f64) {
        let Some((l, fade)) = self.assets.dir(path) else { return };
        let more = (l.folders + l.files).saturating_sub(l.entries.len());
        let cells = grid(l.entries.len().max(6), body, 1.75, body.w * 0.014, body.w * 0.34);
        let before = self.alpha;
        self.alpha *= alpha * fade;
        for (e, r) in l.entries.iter().zip(cells) {
            self.card(r, &entry_spec(e, self.unix));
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
        if files::is_text(path) {
            if let Some(text) = self.assets.preview(path) {
                let c = self.c(self.t.bg, 0.6 * alpha);
                self.g.fill(&body, 6.0 * self.s, c);
                let px = (body.w / 62.0).min(15.0 * self.s);
                let c = self.c(self.t.text2, alpha);
                self.g.push_clip(&body.inset(px * 0.4));
                self.g.text(&text, Font::Mono, px, body.x + px, body.y + px * 0.8, f64::from(1e6f32), Align::Left, c);
                self.g.pop_clip();
                return;
            }
        }
        let rows = [("Size", bytes(size)), ("Location", path.rsplit_once('\\').map_or("", |p| p.0).to_string())];
        self.rows(&rows, body.inset(body.w * 0.02), (body.w * 0.045).min(16.0 * self.s), alpha);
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
