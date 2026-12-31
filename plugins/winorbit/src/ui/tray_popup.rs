//! Themed native Tray Icons popup rendered on WinOrbit's HUD above the bottom-right `^` button.
use orbit_core::{Spring, R, V2};

use super::a;
use super::cards::Hit;
use super::hud::Action;
use super::map::Map;
use crate::sys::gfx::{Align, Font, Gfx, Image, Pixels};
use crate::sys::tray_host::TrayItem;

#[derive(Debug, Clone, PartialEq)]
pub enum TrayAct {
    Click(isize, u32),
    Panel,
}

pub struct TrayEntry {
    pub hwnd: isize,
    pub uid: u32,
    pub tip: String,
    pixels: Option<Pixels>,
    gpu: Option<Image>,
}

#[derive(Default)]
pub struct TrayPopup {
    pub open: bool,
    pub anchor: V2,
    pub items: Vec<TrayEntry>,
    pub show: Spring,
}

impl TrayPopup {
    pub fn open_at(&mut self, anchor: V2, items: Vec<TrayItem>) {
        self.anchor = anchor;
        self.items = items
            .into_iter()
            .map(|i| TrayEntry { hwnd: i.hwnd, uid: i.uid, tip: i.tip, pixels: i.pixels, gpu: None })
            .collect();
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn visible(&self) -> bool {
        self.open || self.show.x > 0.01
    }

    pub fn tick(&mut self, dt: f64) -> bool {
        self.show.settle(self.open as u8 as f64, 30.0, dt, 0.004)
    }

    pub fn reset_gpu(&mut self) {
        for i in &mut self.items {
            i.gpu = None;
        }
    }
}

impl Map {
    pub fn draw_tray_popup(&mut self, g: &mut Gfx) {
        let k = self.tray_popup.show.x.clamp(0.0, 1.0);
        if k <= 0.01 {
            return;
        }
        let (s, t, vp, ptr) = (self.ui(), self.theme_now(), self.vp, self.pointer);
        for item in &mut self.tray_popup.items {
            if item.gpu.is_none() {
                if let Some(p) = &item.pixels {
                    item.gpu = g.image(p).ok();
                }
            }
        }
        let n = self.tray_popup.items.len();
        let cols = n.clamp(1, 5);
        let rows = n.div_ceil(cols).max(1);
        let cell = 40.0 * s;
        let pad = 8.0 * s;
        let foot = 24.0 * s;
        let w = (cols as f64 * cell + pad * 2.0).max(170.0 * s);
        let h = rows as f64 * cell + pad * 2.0 + foot;
        let edge = 10.0 * s;
        let x = (self.tray_popup.anchor.x - w * 0.5).clamp(edge, (vp.w - w - edge).max(edge));
        let y = (self.tray_popup.anchor.y - h - 8.0 * s + 8.0 * s * (1.0 - k)).clamp(edge, (vp.h - h - edge).max(edge));
        let r = R::new(x, y, w, h);

        g.fill(&r.inset(-3.0 * s), 14.0 * s, a(t.bg, 0.35 * k));
        g.fill(&r, 12.0 * s, a(t.card, 0.98 * k));
        g.stroke(&r, 12.0 * s, 1.2 * s, a(t.accent, 0.45 * k));
        if self.tray_popup.open {
            self.hud_hits.push(Hit { rect: r, act: Action::Tray(TrayAct::Panel), thing: None });
        }

        let mut hovered_tip: Option<&str> = None;
        if n == 0 {
            g.text("No background tray icons", Font::Body, 12.5 * s, r.center().x, r.y + pad + cell * 0.3, w - 16.0 * s, Align::Center, a(t.muted, k));
        } else {
            let grid_w = cols as f64 * cell;
            let gx = r.x + (r.w - grid_w) * 0.5;
            for (i, item) in self.tray_popup.items.iter().enumerate() {
                let cr = R::new(gx + (i % cols) as f64 * cell, r.y + pad + (i / cols) as f64 * cell, cell, cell);
                let hi = cr.contains(ptr);
                if hi {
                    hovered_tip = Some(item.tip.as_str());
                    g.fill(&cr.inset(2.0 * s), 8.0 * s, a(t.accent, 0.18 * k));
                    g.stroke(&cr.inset(2.0 * s), 8.0 * s, s, a(t.accent, 0.5 * k));
                }
                let ir = cr.inset(9.0 * s);
                if let Some(img) = &item.gpu {
                    g.draw_image(img, &ir, 3.0 * s, k as f32);
                } else {
                    let ch = item.tip.chars().next().unwrap_or('•').to_uppercase().to_string();
                    g.text(&ch, Font::Bold, 14.0 * s, cr.center().x, cr.center().y - 9.0 * s, cell, Align::Center, a(t.text2, k));
                }
                if self.tray_popup.open {
                    self.hud_hits.push(Hit { rect: cr, act: Action::Tray(TrayAct::Click(item.hwnd, item.uid)), thing: None });
                }
            }
        }
        let fy = r.bottom() - foot;
        g.fill(&R::new(r.x + 12.0 * s, fy, r.w - 24.0 * s, s), 0.0, a(t.border, 0.5 * k));
        let label = hovered_tip.unwrap_or(if n == 0 { "Apps with tray icons appear here" } else { "Left-click: open · Right-click: menu" });
        g.text(label, Font::Body, 11.5 * s, r.center().x, fy + 5.0 * s, r.w - 18.0 * s, Align::Center, a(if hovered_tip.is_some() { t.text } else { t.muted }, k));
    }

    pub fn over_tray_popup(&self, p: V2) -> bool {
        matches!(self.hit(p).map(|h| &h.act), Some(Action::Tray(_)))
    }
}
