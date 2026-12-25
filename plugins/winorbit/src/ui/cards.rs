//! One card, at any size.
//!
//! There are no detail "levels": every element's position, size and opacity is a continuous
//! function of the card's current size on screen. A 20 px icon becomes a labelled tile, then
//! a header with live contents, purely by the camera moving closer.
use std::sync::Arc;

use orbit_core::layout::grid;
use orbit_core::{lerp, smooth, Camera, Col, Theme, R, V2};

use super::assets::Assets;
use super::hud::Action;
use super::world::{preview_rect, Body, Spec, Thing, CAPTION};
use super::{a, ago, bytes, plural};
use crate::data::files::{self, Entry};
use crate::data::loader::ImgSrc;
use crate::data::steam::Game;
use crate::data::telemetry::Telemetry;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::sys::windows::{ThumbReq, Win};

pub struct Hit {
    pub rect: R,
    pub act: Action,
    pub thing: Option<Thing>,
}

/// An ancestor of what is in the middle of the screen.
#[derive(Clone, PartialEq)]
pub struct Crumb {
    pub title: String,
    pub world: R,
}

pub struct Painter<'a> {
    pub g: &'a mut Gfx,
    pub assets: &'a mut Assets,
    pub t: Theme,
    pub cam: &'a Camera,
    pub vp: R,
    /// Physical pixels per logical pixel.
    pub s: f64,
    pub unix: i64,
    pub tele: &'a Telemetry,
    pub hover: Option<&'a Thing>,
    pub selected: Option<isize>,
    pub hits: &'a mut Vec<Hit>,
    pub crumbs: &'a mut Vec<Crumb>,
    pub thumbs: &'a mut Vec<ThumbReq>,
    /// Draw stand-ins instead of asking DWM for live previews.
    pub fake_thumbs: bool,
    /// Opacity applied to everything drawn.
    pub alpha: f64,
}

/// Part of a card's height reserved for its header. Linear, so nested cards keep a fixed
/// place inside their parent at every zoom.
const HEAD: f64 = 0.2;

impl Painter<'_> {
    pub fn c(&self, c: Col, alpha: f64) -> Col {
        a(c, alpha * self.alpha)
    }

    fn hovered(&self, t: &Thing) -> bool {
        self.hover == Some(t)
    }

    pub fn crumb(&mut self, title: &str, sr: &R) {
        let c = self.vp.center();
        if self.cam.lz - self.cam.home_lz() < 0.1 {
            return; // at home, whatever happens to be in the middle is not where we are
        }
        if sr.contains(c) && (sr.w > self.vp.w * 0.5 || sr.h > self.vp.h * 0.6) {
            self.crumbs.push(Crumb { title: title.into(), world: self.cam.to_world(*sr) });
        }
    }

    pub fn icon(&mut self, src: Option<&ImgSrc>, r: &R, alpha: f64, fallback: &str) {
        if let Some(ImgSrc::Glyph(ch)) = src {
            let c = self.c(self.t.accent, 0.95 * alpha);
            let px = r.h * 0.74;
            self.g.text(ch.encode_utf8(&mut [0; 4]), Font::Icon, px, r.center().x, r.center().y - px * 0.5, r.w * 2.0, Align::Center, c);
            return;
        }
        if let Some((img, fade)) = src.and_then(|s| self.assets.image(s, r.w)) {
            self.g.draw_image(img, r, 0.0, fade * (alpha * self.alpha) as f32);
            return;
        }
        if src.is_some_and(|s| !self.assets.missing(s)) {
            let c = self.c(self.t.muted, 0.12 * alpha); // still loading
            return self.g.fill(&r.inset(r.w * 0.08), r.w * 0.2, c);
        }
        // Monogram for things without an icon.
        let c = self.c(self.t.accent3, 0.22 * alpha);
        self.g.fill(r, r.w * 0.24, c);
        let ch: String = fallback.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let c = self.c(self.t.text, 0.85 * alpha);
        self.g.text(&ch, Font::Bold, r.h * 0.5, r.center().x, r.y + r.h * 0.17, r.w * 2.0, Align::Center, c);
    }

    fn button(&mut self, label: &str, right: f64, y: f64, px: f64, alpha: f64, act: Action) -> f64 {
        let w = self.g.text_width(label, Font::Bold, px) + px * 1.6;
        let r = R::new(right - w, y, w, px * 2.0);
        if alpha > 0.02 {
            let c = self.c(self.t.accent, 0.16 * alpha);
            self.g.fill(&r, px * 0.5, c);
            let c = self.c(self.t.accent, alpha);
            self.g.text(label, Font::Bold, px, r.center().x, r.y + px * 0.33, w, Align::Center, c);
        }
        if alpha > 0.5 {
            self.hits.push(Hit { rect: r, act, thing: None });
        }
        r.x - px * 0.6
    }

    pub fn card(&mut self, sr: R, spec: &Spec) {
        if !sr.intersects(&self.vp) || sr.w < 2.0 || self.alpha < 0.01 {
            return;
        }
        self.hits.push(Hit { rect: sr, act: Action::Primary(spec.thing.clone()), thing: Some(spec.thing.clone()) });
        match &spec.body {
            Body::Window(w) => self.window(sr, spec, w),
            Body::Game(g) => self.game(sr, spec, g),
            _ => self.plain(sr, spec),
        }
    }

    // ---- windows ----------------------------------------------------------------------

    fn window(&mut self, sr: R, spec: &Spec, win: &Win) {
        let s = self.s;
        let live = preview_rect(sr, win);
        let dock = matches!(spec.thing, Thing::Dock(_));
        let on = (self.selected == Some(win.hwnd) && !dock) || (self.selected.is_none() && self.hovered(&spec.thing));
        let cap = sr.h * CAPTION;
        let px = (cap * 0.5).min(19.0 * s);
        let isz = (cap * 0.72).min(30.0 * s);
        let y = live.y - cap * 0.5;

        if on {
            let c = self.c(self.t.accent, 0.1);
            self.g.fill(&live.inset(-7.0 * s), 9.0 * s, c);
        }
        let c = self.c(if on { self.t.accent } else { self.t.border }, if on { 1.0 } else { 0.7 });
        let edge = if on { 2.5 * s } else { 1.0 * s };
        self.g.stroke(&live.inset(-edge), 3.0 * s, edge, c);

        self.icon(spec.icon.as_ref(), &R::new(live.x, y - isz / 2.0, isz, isz), 1.0, &win.app);
        let mut right = live.right();
        if on && live.w > 120.0 * s {
            let r = R::new(right - isz, y - isz / 2.0, isz, isz);
            let c = self.c(self.t.err, 0.18);
            self.g.fill(&r, isz * 0.25, c);
            let c = self.c(self.t.err, 1.0);
            let d = isz * 0.22;
            let m = r.center();
            let w = (isz * 0.07).max(1.2);
            self.g.line(V2 { x: m.x - d, y: m.y - d }, V2 { x: m.x + d, y: m.y + d }, w, c);
            self.g.line(V2 { x: m.x + d, y: m.y - d }, V2 { x: m.x - d, y: m.y + d }, w, c);
            self.hits.push(Hit { rect: r, act: Action::Close(win.hwnd), thing: Some(spec.thing.clone()) });
            right -= isz * 1.3;
        }
        let stats = smooth(210.0, 300.0, live.w / s);
        if let Some(p) = self.tele.proc_for(&win.exe).filter(|_| stats > 0.02) {
            let busy = p.cpu >= 10.0;
            let label = format!("{:.0}%  {}", p.cpu, bytes(p.mem));
            let c = self.c(if busy { self.t.warn } else { self.t.muted }, stats);
            let w = self.g.text(&label, Font::Mono, px * 0.82, right, y - px * 0.54, live.w * 0.4, Align::Right, c);
            right -= w + px;
        }
        let x = live.x + isz * 1.3;
        let c = self.c(if on { self.t.text } else { self.t.text2 }, 1.0);
        self.g.text(&win.title, if on { Font::Bold } else { Font::Body }, px, x, y - px * 0.68, right - x, Align::Left, c);

        if self.fake_thumbs || win.minimized {
            let c = self.c(self.t.card_hi, 1.0);
            self.g.fill(&live, 0.0, c);
            let i = live.w.min(live.h) * 0.3;
            self.icon(spec.icon.as_ref(), &R::centered(live.center(), i, i), 0.9, &win.app);
            if win.minimized {
                let px = (live.h * 0.07).min(16.0 * s);
                let c = self.c(self.t.muted, 1.0);
                self.g.text("minimised", Font::Body, px, live.center().x, live.center().y + i * 0.7, live.w, Align::Center, c);
            }
        } else {
            let c = self.c(self.t.card, 1.0);
            self.g.fill(&live, 0.0, c);
            self.thumbs.push(ThumbReq { hwnd: win.hwnd, rect: live, alpha: self.alpha, dock });
        }
    }

    // ---- games ------------------------------------------------------------------------

    fn game(&mut self, sr: R, spec: &Spec, game: &Game) {
        let w = sr.w / self.s;
        let radius = (sr.w * 0.05).min(12.0 * self.s);
        let c = self.c(self.t.card_hi, 1.0);
        self.g.fill(&sr, radius, c);
        let info = smooth(185.0, 270.0, w);
        // Close up, the cover gives way to the wide artwork with the details below it.
        let deep = smooth(420.0, 640.0, w);
        let cover = spec.icon.as_ref().and_then(|i| self.assets.image(i, sr.h));
        let missing = cover.is_none();
        if let Some((img, fade)) = cover {
            // Games that would have to be downloaded first stand back a little.
            let here = if game.installed() || self.hover == Some(&spec.thing) { 1.0 } else { 0.62 };
            self.g.draw_image(img, &sr, radius, fade * ((1.0 - 0.8 * deep) * here * self.alpha) as f32);
        }
        if missing || deep > 0.0 {
            let k = if missing { 1.0 } else { 0.0 };
            let px = (sr.w * 0.11).min(26.0 * self.s);
            let c = self.c(self.t.text, k * (1.0 - info));
            self.g.text(&game.name, Font::Bold, px, sr.center().x, sr.center().y - px, sr.w * 0.9, Align::Center, c);
        }
        if info > 0.01 {
            let ph = sr.h * lerp(0.26, 0.56, deep);
            // Reaches under the artwork's rounded corners.
            let panel = R::new(sr.x, sr.bottom() - ph - radius * deep, sr.w, ph + radius * deep);
            let c = self.c(self.t.bg, info * lerp(0.86, 0.94, deep));
            self.g.fill(&panel, radius, c);
            if deep > 0.01 {
                let hero = R::new(sr.x, sr.y, sr.w, sr.h - ph);
                if let Some(h) = &game.hero {
                    if let Some((img, fade)) = self.assets.image(&ImgSrc::File(h.clone()), hero.w) {
                        self.g.draw_image(img, &hero, radius, fade * (deep * self.alpha) as f32);
                    }
                }
            }
            let px = (sr.w * 0.075).min(24.0 * self.s);
            let (x, mut y) = (sr.x + sr.w * 0.06, panel.bottom() - ph + ph.min(sr.h * 0.3) * 0.12);
            let tw = sr.w * 0.88;
            let c = self.c(self.t.text, info);
            self.g.text(&game.name, Font::Bold, px, x, y, tw, Align::Left, c);
            y += px * 1.5;
            let c = self.c(self.t.text2, info * (1.0 - deep));
            self.g.text(&spec.sub, Font::Body, px * 0.72, x, y, tw, Align::Left, c);
            if deep > 0.01 {
                let last = if game.last_played > 0 { ago(self.unix, game.last_played) } else { "never".into() };
                let mut rows = vec![
                    ("Last session", last),
                    ("On disk", if game.bytes > 0 { bytes(game.bytes) } else if game.shortcut { "added by you".into() } else { "not installed".into() }),
                    ("Steam app", game.id.to_string()),
                ];
                if game.minutes > 0 {
                    rows.insert(0, ("Played", format!("{:.1} hours", game.minutes as f64 / 60.0)));
                }
                self.rows(&rows, R::new(x, y, tw, panel.bottom() - y), px * 0.72, deep);
            }
            self.button(if game.installed() { "Play" } else { "Install" }, sr.right() - sr.w * 0.06, sr.bottom() - px * 2.4, px * 0.75, smooth(270.0, 340.0, w), Action::Open(spec.thing.clone()));
        }
        self.outline(&sr, radius, &spec.thing);
    }

    fn outline(&mut self, sr: &R, radius: f64, t: &Thing) {
        if self.hovered(t) {
            let c = self.c(self.t.accent, 0.95);
            self.g.stroke(sr, radius, 1.6 * self.s, c);
        }
    }

    fn rows(&mut self, rows: &[(&str, String)], r: R, px: f64, alpha: f64) {
        for (i, (k, v)) in rows.iter().enumerate() {
            let y = r.y + i as f64 * px * 1.9;
            if y + px * 1.5 > r.bottom() {
                break;
            }
            let c = self.c(self.t.muted, alpha);
            self.g.text(k, Font::Body, px, r.x, y, r.w * 0.45, Align::Left, c);
            let c = self.c(self.t.text, alpha);
            self.g.text(v, Font::Mono, px * 0.95, r.right(), y, r.w * 0.55, Align::Right, c);
        }
    }

    // ---- everything else --------------------------------------------------------------

    fn plain(&mut self, sr: R, spec: &Spec) {
        let s = self.s;
        let (w, h) = (sr.w / s, sr.h / s);
        // Wide, short cards read as a list row; the style dissolves as they grow.
        let row = smooth(2.4, 3.2, w / h) * (1.0 - smooth(95.0, 170.0, h));
        // Apps and links have no contents to reveal, so they stay a tile that simply grows.
        let link = matches!(spec.body, Body::Link | Body::App { .. });
        let m = if link { row } else { smooth(162.0, 180.0, w).max(row) };
        let label = smooth(50.0, 72.0, w) * (1.0 - m);
        let inside = smooth(165.0, 215.0, w) * (1.0 - row);
        let on = self.hovered(&spec.thing);
        let radius = (sr.w.min(sr.h) * 0.12).min(12.0 * s);

        let solid = m.max(smooth(120.0, 200.0, w));
        let bg = lerp(0.35 * label, 0.92, solid) + if on { 0.25 } else { 0.0 };
        let c = self.c(if on { self.t.card_hi } else { self.t.card }, bg.min(1.0) * smooth(4.0, 20.0, w));
        self.g.fill(&sr, radius, c);
        if solid > 0.02 && !on {
            let c = self.c(self.t.border, 0.55 * solid);
            self.g.stroke(&sr, radius, s, c);
        }

        // Header geometry for the row and the card form, blended.
        let head = lerp(sr.h * HEAD, sr.h, row);
        let k = (w / 240.0).sqrt().clamp(0.7, 2.2) * s;
        let title_px = lerp((14.0 * k).min(head * 0.4), (sr.h * 0.36).min(14.0 * s), row);
        let pad = lerp(sr.w * 0.035, sr.h * 0.18, row);

        // Icon: centred in a tile, then top-left of the header.
        let ts = (sr.w.min(sr.h) * lerp(0.74, 0.52, label)).min(150.0 * s);
        let tile = R::centered(V2 { x: sr.center().x, y: sr.center().y - sr.h * 0.11 * label }, ts, ts);
        let hs = head * lerp(0.6, 0.66, row);
        let header = R::new(sr.x + pad, sr.y + (head - hs) / 2.0, hs, hs);
        let ir = tile.lerp(&header, m);
        self.icon(spec.icon.as_ref(), &ir, 1.0, &spec.title);

        // Title: caption under the tile, then beside the icon.
        let tile_px = (sr.w * 0.115).clamp(9.5 * s, if link { (12.5 * s).max(title_px) } else { 12.5 * s });
        let px = lerp(tile_px, title_px, m);
        // Out while the icon sweeps past, back in once it has settled.
        let vis = smooth(0.55, 1.0, label).max(smooth(0.6, 1.0, m));
        let tw = self.g.text_width(&spec.title, Font::Body, px).min(sr.w * 0.92);
        let sub_vis = smooth(165.0, 215.0, w) * smooth(0.7, 1.0, m) * (1.0 - row);
        let cap = V2 { x: sr.center().x - tw / 2.0, y: tile.bottom() + sr.h * 0.05 };
        let beside = V2 { x: header.right() + pad.max(5.0 * s), y: sr.y + head * 0.5 - title_px * lerp(0.68, 1.16, sub_vis) };
        let (mut x, y) = (lerp(cap.x, beside.x, m), lerp(cap.y, beside.y, m));
        if m > 0.5 {
            x = x.max(ir.right() + 5.0 * s);
        }
        let age = smooth(150.0, 200.0, w) * row;
        let open = smooth(430.0, 560.0, w) * (1.0 - row);
        let right = sr.right() - pad - lerp(0.0, 62.0 * s, age) - lerp(0.0, sr.w * 0.26, open);
        let max = lerp(sr.w * 0.94, right - x, m);
        let c = self.c(self.t.text, vis * if on || m > 0.5 { 1.0 } else { 0.85 });
        self.g.text(&spec.title, Font::Body, px, x, y, max, Align::Left, c);
        if age > 0.02 {
            let c = self.c(self.t.muted, age);
            self.g.text(&spec.sub, Font::Mono, title_px * 0.78, sr.right() - pad, sr.center().y - title_px * 0.52, 70.0 * s, Align::Right, c);
        }
        if sub_vis > 0.02 {
            let sub = self.summary(spec);
            let c = self.c(self.t.muted, sub_vis);
            self.g.text(&sub, Font::Body, title_px * 0.78, x, y + title_px * 1.42, max, Align::Left, c);
        }
        if link && row < 0.5 {
            let y = cap.y + px * 1.5;
            let fits = smooth(px * 0.9, px * 1.3, sr.bottom() - y);
            let c = self.c(self.t.muted, smooth(115.0, 160.0, w) * fits);
            self.g.text(&spec.sub, Font::Body, px * 0.8, sr.center().x, y, sr.w * 0.9, Align::Center, c);
        }
        if let Body::App { running: Some(_), .. } = spec.body {
            let d = (sr.w * 0.035).clamp(1.8 * s, 5.0 * s);
            let c = self.c(self.t.ok, 1.0);
            self.g.disc(V2 { x: sr.right() - d * 2.4, y: sr.y + d * 2.4 }, d, c);
        }
        if open > 0.02 {
            let bpx = (title_px * 0.72).min(16.0 * s);
            let by = if link { sr.bottom() - pad - bpx * 2.0 } else { sr.y + (head - bpx * 2.0) / 2.0 };
            let mut r = sr.right() - pad;
            let verb = if matches!(spec.body, Body::App { .. } | Body::Link) { "Launch" } else { "Open" };
            r = self.button(verb, r, by, bpx, open, Action::Open(spec.thing.clone()));
            if let Thing::Folder(p) = &spec.thing {
                self.button("Terminal", r, by, bpx, open, Action::Terminal(p.clone()));
            }
        }
        if inside > 0.01 {
            let body = R::new(sr.x + sr.w * 0.03, sr.y + sr.h * HEAD, sr.w * 0.94, sr.h * (1.0 - HEAD) - sr.w * 0.03);
            match (&spec.thing, &spec.body) {
                (Thing::Folder(p), _) => {
                    self.crumb(&spec.title, &sr);
                    self.folder(body, p, inside);
                }
                (Thing::File(p), Body::File { size }) => {
                    self.crumb(&spec.title, &sr);
                    self.file(body, p, *size, inside);
                }
                _ => {}
            }
        }
        self.outline(&sr, radius, &spec.thing);
    }

    /// Header line of a card: the facts worth knowing before opening it.
    fn summary(&mut self, spec: &Spec) -> String {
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

    fn folder(&mut self, body: R, path: &Arc<str>, alpha: f64) {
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

    fn file(&mut self, body: R, path: &Arc<str>, size: u64, alpha: f64) {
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
