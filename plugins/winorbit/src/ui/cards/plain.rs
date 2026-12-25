//! The card of everything else: from tile or list row to a header with contents.
use orbit_core::{lerp, smooth, R, V2};

use super::Painter;
use crate::sys::gfx::{Align, Font};
use crate::ui::hud::Action;
use crate::ui::world::{Body, Spec, Thing};

/// Part of a card's height reserved for its header. Linear, so nested cards keep a fixed
/// place inside their parent at every zoom.
const HEAD: f64 = 0.2;

impl Painter<'_> {
    // ---- everything else --------------------------------------------------------------

    pub(super) fn plain(&mut self, sr: R, spec: &Spec) {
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
        let sub_vis = smooth(165.0, 215.0, w) * smooth(0.7, 1.0, m) * (1.0 - row);
        let beside = V2 { x: header.right() + pad.max(5.0 * s), y: sr.y + head * 0.5 - title_px * lerp(0.68, 1.16, sub_vis) };
        let cap_y = tile.bottom() + sr.h * 0.05;
        let age = smooth(150.0, 200.0, w) * row;
        let open = smooth(430.0, 560.0, w) * (1.0 - row);
        let right = sr.right() - pad - lerp(0.0, 62.0 * s, age) - lerp(0.0, sr.w * 0.26, open);
        let mut x = beside.x.max(ir.right() + 5.0 * s);
        let y = lerp(cap_y, beside.y, m);
        let mut max = right - x;
        if vis > 0.01 {
            let tw = if m < 0.99 { self.g.text_width(&spec.title, Font::Body, px).min(sr.w * 0.92) } else { 0.0 };
            x = lerp(sr.center().x - tw / 2.0, beside.x, m);
            if m > 0.5 {
                x = x.max(ir.right() + 5.0 * s);
            }
            max = lerp(sr.w * 0.94, right - x, m);
            let c = self.c(self.t.text, vis * if on || m > 0.5 { 1.0 } else { 0.85 });
            self.g.text(&spec.title, Font::Body, px, x, y, max, Align::Left, c);
        }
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
            let y = cap_y + px * 1.5;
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
}
