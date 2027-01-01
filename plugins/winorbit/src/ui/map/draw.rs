//! Draws a frame: wallpaper, backdrop, clusters and their cards.
use orbit_core::layout::{shelf_body, shelf_title, TITLE_H};
use orbit_core::{lerp, smooth, Theme, R, V2};

use super::state::NEAR;
use super::Map;
use crate::data::loader::ImgSrc;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::sys::shell::unix;
use crate::sys::windows::ThumbReq;
use crate::ui::a;
use crate::ui::cards::{Hit, Painter};
use crate::ui::hud::Action;
use crate::ui::pin_menu::pin_group_of;
use crate::ui::pulse::{shine, swell};
use crate::ui::widgets::{self, DrawCtx};
use crate::ui::world::{Cluster, Item, Thing};

impl Map {
    pub fn draw(&mut self, g: &mut Gfx, thumbs: &mut Vec<ThumbReq>) {
        self.assets.upload(g);
        self.assets.reader.drawn = self.assets.now;
        self.hits.clear();
        self.crumbs.clear();
        let t = self.theme_now();
        let z = self.cam.zoom();
        let rel = self.cam.lz - self.cam.home_lz();
        let v = self.cfg.visualiser;
        let papered = self.wallpaper_src.as_ref().is_some_and(|src| {
            let Some((img, fade)) = self.assets.image(src, self.vp.w.max(self.vp.h)) else { return false };
            // Drifts a little closer while zooming in, and steps back so contents stay readable.
            let near = smooth(0.0, NEAR, rel);
            let at = self.vp.scaled(1.0 + 0.08 * near + swell(&v, &self.pulse.now));
            g.draw_image(img, &at, 0.0, fade);
            if let ImgSrc::File(path) = src {
                shine(g, &mut self.assets, path, &at, &v, &self.pulse.now, 1.0 - near);
            }
            let dim = self.cfg.wallpaper_dim;
            g.fill(&self.vp, 0.0, a(t.bg, lerp(dim, dim.max(0.8), near)));
            true
        });
        self.backdrop(g, &t, rel, !papered);

        let dim = lerp(1.0, 0.35, self.palette.show.x * (!self.palette.text.trim().is_empty()) as u8 as f64);
        let mut p = Painter {
            g,
            assets: &mut self.assets,
            t,
            cam: &self.cam,
            vp: self.vp,
            s: self.s,
            touch: self.touch,
            unix: unix(std::time::SystemTime::now()),
            tele: &self.tele,
            hover: self.hover.as_ref(),
            selected: self.selected,
            hits: &mut self.hits,
            crumbs: &mut self.crumbs,
            thumbs,
            fake_thumbs: self.fake_thumbs,
            pictures: &self.pictures,
            alpha: dim,
        };
        p.ring(self.cam.to_screen(self.world.hub.get()), &v, &self.pulse);
        p.hub(self.cam.to_screen(self.world.hub.get()), &self.clock, &self.insights);
        let held = self.hold.as_ref().map(|h| &*h.id);
        let is_held = |c: &&Cluster| held == Some(&*c.id);
        let list = &self.world.clusters;
        // The one in the user's hand goes on top.
        for c in list.iter().filter(|c| !is_held(c)).chain(list.iter().filter(is_held)) {
            let sr = self.cam.to_screen(c.place.get());
            if !sr.intersects(&self.vp) {
                continue;
            }
            p.alpha = 1.0;
            let th = Thing::Cluster(c.id.clone());
            p.hits.push(Hit { rect: sr, act: Action::Primary(th.clone()), thing: Some(th) });
            p.crumb(&c.title, &sr);
            let radius = (12.0 * z).min(26.0 * self.s);
            let drop_hl = self.card_drag.as_ref().and_then(|d| d.drop_highlight(&c.id));
            let fill_alpha = match drop_hl {
                Some(true) => 0.88,
                Some(false) => if papered { 0.74 } else { 0.56 },
                None => if papered { 0.66 } else { 0.42 },
            };
            p.g.fill(&sr, radius, a(t.card, fill_alpha));
            let near = matches!(p.hover, Some(Thing::Cluster(id)) if id == &c.id);
            if is_held(&c) || drop_hl == Some(true) {
                if is_held(&c) {
                    p.g.fill(&sr, radius, a(t.card, 0.92));
                } else {
                    p.g.fill(&sr, radius, a(t.accent, 0.14));
                }
                p.g.stroke(&sr, radius, 2.2 * self.s, a(t.accent, 0.95));
            } else if drop_hl == Some(false) {
                p.g.stroke(&sr, radius, 1.5 * self.s, a(t.accent, 0.55));
            } else {
                p.g.stroke(&sr, radius, self.s, a(t.border, if near { 0.9 } else { 0.45 }));
            }
            if near && sr.h < self.vp.h * 0.9 {
                // Resize handle.
                let (x, y, s) = (sr.right(), sr.bottom(), self.s);
                for d in [9.0, 14.0, 19.0] {
                    let (from, to) = (V2 { x: x - d * s, y: y - 5.0 * s }, V2 { x: x - 5.0 * s, y: y - d * s });
                    p.g.line(from, to, 1.6 * s, a(t.text2, 0.9));
                }
            }
            if c.is_dock() {
                for i in &c.items {
                    p.alpha = i.show.x.clamp(0.0, 1.0) * lerp(0.14, 1.0, i.lit.x.clamp(0.0, 1.0));
                    p.card(self.cam.to_screen(i.place.get()), &i.spec);
                }
                continue;
            }
            let px = (TITLE_H * z * 0.44).min(24.0 * self.s);
            let (x, y) = (sr.x + 14.0 * z, sr.y + TITLE_H * z * 0.62 - px * 0.68);
            let w = p.g.text(&c.title, Font::Bold, px, x, y, sr.w * 0.5, Align::Left, t.text);
            let header_btn_w = if px >= 8.0 * self.s {
                let bh = (TITLE_H * z * 0.62).clamp(20.0 * self.s, 28.0 * self.s);
                let bw = bh;
                let bx = sr.right() - bw - 10.0 * z;
                let by = sr.y + (TITLE_H * z - bh) * 0.5;
                let br = R::new(bx, by, bw, bh);
                let hit_r = br.inset(-4.0 * self.s);
                let hi = hit_r.contains(self.pointer);
                if let Some(group) = pin_group_of(&c.id) {
                    p.g.fill(&br, bh * 0.35, a(t.accent, if hi { 0.38 } else { 0.2 }));
                    p.g.stroke(&br, bh * 0.35, if hi { 1.4 * self.s } else { self.s }, a(t.accent, if hi { 0.95 } else { 0.6 }));
                    p.g.text("+", Font::Bold, bh * 0.68, br.center().x, br.center().y - bh * 0.46, bw, Align::Center, if hi { t.text } else { t.accent });
                    p.hits.push(Hit { rect: hit_r, act: Action::AddPinMenu(group), thing: None });
                    bw + 16.0 * z
                } else if let Some(wid) = widgets::widget_id_of(&c.id) {
                    let fill = if hi { a(t.err, 0.28) } else { a(t.border, 0.22) };
                    let stroke = if hi { a(t.err, 0.9) } else { a(t.border, 0.5) };
                    p.g.fill(&br, bh * 0.35, fill);
                    p.g.stroke(&br, bh * 0.35, if hi { 1.4 * self.s } else { self.s }, stroke);
                    p.g.text("×", Font::Bold, bh * 0.68, br.center().x, br.center().y - bh * 0.46, bw, Align::Center, if hi { t.err } else { t.text2 });
                    p.hits.push(Hit { rect: hit_r, act: Action::Widget(widgets::WidgetAct::Remove(wid.into())), thing: None });
                    bw + 16.0 * z
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let room = sr.w - w - 44.0 * z - header_btn_w;
            p.g.text(&c.note, Font::Body, px * 0.88, sr.right() - 14.0 * z - header_btn_w, y + px * 0.1, room, Align::Right, t.muted);
            if c.is_widget() {
                if let Some(w) = widgets::widget_id_of(&c.id).and_then(|id| self.cfg.widget(id)) {
                    let body = R::new(sr.x + 10.0 * z, sr.y + TITLE_H * z + 4.0 * z, (sr.w - 20.0 * z).max(1.0), (sr.h - TITLE_H * z - 14.0 * z).max(1.0));
                    let focused = self.widget_focus.as_deref() == Some(w.id.as_str());
                    let mut ctx = DrawCtx { g: p.g, t, s: self.s, z, pointer: self.pointer, focused, draft: &self.widget_draft, hits: p.hits };
                    widgets::get(&w.kind).draw(&mut ctx, w, body);
                }
                continue;
            }
            if c.items.is_empty() {
                let px = px * 0.95;
                p.g.text(c.hint, Font::Body, px, sr.center().x, sr.center().y, sr.w * 0.9, Align::Center, t.muted);
            }
            for s in &c.shelves {
                let r = self.cam.to_screen(s.place.get());
                if !r.intersects(&self.vp) {
                    continue;
                }
                let th = Thing::Shelf(s.id.clone());
                let on = p.hover == Some(&th);
                p.hits.push(Hit { rect: r, act: Action::Primary(th.clone()), thing: Some(th) });
                p.crumb(&s.title, &r);
                let radius = (8.0 * z).min(18.0 * self.s);
                p.g.fill(&r, radius, a(t.bg, 0.38));
                p.g.stroke(&r, radius, self.s, a(if on { t.accent } else { t.border }, if on { 0.9 } else { 0.35 }));
                let th = shelf_title(r, z);
                let px = (th * 0.5).min(26.0 * self.s);
                let (x, y) = (r.x + th * 0.35, r.y + th * 0.5 - px * 0.68);
                let w = p.g.text(&s.title, Font::Bold, px, x, y, r.w * 0.75, Align::Left, t.text);
                if let Some(all) = s.screen.filter(|m| m.w > 0.0 && m.h > 0.0).map(|m| shelf_body(s.place.get()).fit(m.w / m.h)) {
                    let all = self.cam.to_screen(all);
                    p.g.fill(&all, 0.0, a(t.bg, 0.6));
                    p.g.stroke(&all.inset(-self.s), 0.0, self.s, a(t.border, 0.6));
                }
                // The windows in the picture of a workspace have no captions.
                let pointed = |i: &&Item| match (&i.spec.thing, p.selected) {
                    (Thing::Window(h), Some(on)) => *h == on,
                    (t, _) => p.hover == Some(t),
                };
                let name = if s.screen.is_some() {
                    c.items.iter().filter(|i| i.spec.shelf.as_ref() == Some(&s.id)).find(pointed)
                } else {
                    None
                };
                let count_buf;
                let label: &str = match name {
                    Some(i) => &i.spec.title,
                    None => {
                        count_buf = s.count.to_string();
                        &count_buf
                    }
                };
                p.g.text(label, Font::Body, px * 0.86, r.right() - th * 0.35, y + px * 0.1, r.w - w - th, Align::Right, t.muted);
            }
            for i in &c.items {
                let show = i.show.x.clamp(0.0, 1.0);
                p.alpha = show * lerp(0.14, 1.0, i.lit.x.clamp(0.0, 1.0));
                p.card(self.cam.to_screen(i.place.get()).scaled(lerp(0.86, 1.0, show)), &i.spec);
            }
        }
        for (n, line) in self.hold.iter().flat_map(|h| h.lines).enumerate() {
            let Some(v) = line else { continue };
            let at = self.cam.to_screen(R::new(v, v, 0.0, 0.0));
            let (from, to) = if n == 0 {
                (V2 { x: at.x, y: 0.0 }, V2 { x: at.x, y: self.vp.h })
            } else {
                (V2 { x: 0.0, y: at.y }, V2 { x: self.vp.w, y: at.y })
            };
            g.line(from, to, 1.2 * self.s, a(t.accent, 0.7));
        }
    }

    /// Orbit rings and a parallax star field; both fade as the camera gets close.
    fn backdrop(&self, g: &mut Gfx, t: &Theme, rel: f64, stars: bool) {
        let far = 1.0 - smooth(0.4, 2.2, rel);
        if far <= 0.01 {
            return;
        }
        let c = self.cam.c;
        for i in 0..if stars { 110u32 } else { 0 } {
            let h = |k: u32| (i.wrapping_mul(k) >> 8) as f64 / (1u32 << 24) as f64;
            let depth = 0.12 + 0.3 * h(0x9E37_79B1);
            let k = (rel * depth).exp();
            let wrap = |f: f64, c: f64, span: f64| ((f - 0.5) * span * k - c * depth * k).rem_euclid(span);
            let x = wrap(h(0x85EB_CA6B), c.x, self.vp.w);
            let y = wrap(h(0xC2B2_AE35), c.y, self.vp.h);
            let d = (1.0 + 1.2 * h(0x27D4_EB2F)) * self.s;
            g.fill(&R::new(x, y, d, d), 0.0, a(t.muted, (0.25 + depth) * far));
        }
        let hub = self.cam.to_screen(self.world.hub.get());
        for (i, k) in [1.45, 2.15, 3.0].into_iter().enumerate() {
            let r = hub.w / 2.0 * k;
            g.orbit(hub.center(), r * 1.25, r, self.s, a(t.ring, far * (0.9 - 0.2 * i as f64)), &self.vp);
        }
    }
}
