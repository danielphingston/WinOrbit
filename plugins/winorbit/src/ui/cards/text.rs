//! The visible part of a text file.
use std::sync::Arc;

use orbit_core::{Theme, R};

use crate::data::text::BLOCK;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::ui::a;
use crate::ui::assets::Assets;

/// Draws the visible rows of a text file and its scroll bar. `alone` is for one that is read by itself rather than on a
/// card. False if there is no text to show.
pub fn draw_text(g: &mut Gfx, assets: &mut Assets, t: &Theme, vp: &R, s: f64, body: R, path: &Arc<str>, alpha: f64, alone: bool) -> bool {
    let (back, text) = (a(t.bg, 0.6 * alpha), a(t.text2, alpha));
    let (bar, grip) = (a(t.border, 0.5 * alpha), a(t.accent, 0.7 * alpha));
    let px = (body.w / 62.0).min(15.0 * s);
    let area = body.inset(px * 0.4);
    let (row, y0) = (g.text_height("0", Font::Mono, px), area.y + px * 0.4);
    let page = assets.text(path);
    (page.area, page.fit) = (area, ((area.bottom() - y0) / row).max(1.0));
    page.large = alone || area.w > vp.w * 0.6 && page.fit > 4.0;
    page.bar = None;
    let Some(chunk) = &page.chunk else { return false };
    g.fill(&body, 6.0 * s, back);
    g.push_clip(&area);
    let top = page.row();
    for (i, block) in chunk.blocks.iter().enumerate().skip(top as usize / BLOCK) {
        let y = y0 + ((i * BLOCK) as f64 - top) * row;
        if y > area.bottom() {
            break;
        }
        g.text(block, Font::Mono, px, body.x + px, y, f64::from(1e6f32), Align::Left, text);
    }
    g.pop_clip();
    if page.large && page.overflows() {
        let (at, shown) = page.span();
        let track = R::new(area.right() - 16.0 * s, area.y, 16.0 * s, area.h);
        let h = (track.h * shown).max(30.0 * s);
        let y = track.y + (track.h - h) * (at / (1.0 - shown).max(1e-9)).clamp(0.0, 1.0);
        g.fill(&R::new(track.x + 5.0 * s, track.y, 6.0 * s, track.h), 3.0 * s, bar);
        g.fill(&R::new(track.x + 5.0 * s, y, 6.0 * s, h), 3.0 * s, grip);
        page.bar = Some(track);
    }
    true
}
