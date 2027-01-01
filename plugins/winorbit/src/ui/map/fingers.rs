//! What fingers need of the map: larger controls, halves of the screen to drop a window on, and a way out by tapping.
use orbit_core::layout::Grip;
use orbit_core::{lerp, Side, R, V2};

use super::Map;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::ui::a;
use crate::ui::hud::Action;
use crate::ui::world::Thing;

/// How much larger the controls are for fingers.
const FINGER: f64 = 1.32;
/// A file on a card narrower than this, in logical pixels, cannot be told from the next.
const CLEAR: f64 = 96.0;
/// Share of the width at either side where a carried window takes that half.
const EDGE: f64 = 0.14;

impl Map {
    /// Physical pixels per logical pixel for the controls over the map.
    pub fn ui(&self) -> f64 {
        self.s * lerp(1.0, FINGER, self.finger.x.clamp(0.0, 1.0))
    }

    /// Takes the block at this point as a whole, wherever on it that is. Its edges resize it.
    pub fn lift(&mut self, p: V2) -> bool {
        self.take_by(p, Some(Grip::Move))
    }

    /// The folder that a tap on this point means: that of a file whose card is still too small to choose it by.
    pub fn folder_around(&self, p: V2) -> Option<(Thing, R)> {
        if self.over_hud(p) {
            return None;
        }
        let mut under = self.hits.iter().rev().filter(|h| h.rect.contains(p));
        let card = under.next().filter(|h| matches!(h.thing, Some(Thing::File(_))) && h.rect.w < CLEAR * self.s)?;
        let folder = under.find(|h| matches!(h.thing, Some(Thing::Folder(_))) && h.rect.w > card.rect.w)?;
        let (t, r) = (folder.thing.clone()?, self.cam.to_world(folder.rect));
        // Inside it nothing gets any larger by going there.
        (!same_view(self.framing_of(&t, r), self.cam.destination(), 40.0 * self.s)).then_some((t, r))
    }

    /// The half that the carried window would get.
    pub fn split_side(&self) -> Option<Side> {
        let (_, p) = self.split?;
        side(p.x / self.vp.w.max(1.0))
    }

    /// Whether a tap here means "back out": on the title or the ground of what is already being looked at. A finger has no
    /// Esc. Files and folders are left out, as a double tap opens those.
    pub fn tap_leads_out(&self, p: V2) -> bool {
        if self.palette.open || self.menu.open || self.over_hud(p) || self.at_home() || self.cam.in_flight() {
            return false;
        }
        match self.hit(p).map(|h| (&h.act, h.rect)) {
            Some((Action::Primary(t @ (Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_))), rect)) => {
                same_view(self.framing_of(t, self.cam.to_world(rect)), self.cam.destination(), 40.0 * self.s)
            }
            _ => false,
        }
    }

    pub(in crate::ui) fn draw_split(&self, g: &mut Gfx) {
        let Some((h, p)) = self.split else { return };
        let (s, t, vp) = (self.ui(), self.theme_now(), self.vp);
        let to = self.split_side();
        for at in [Side::Left, Side::Right] {
            let on = to == Some(at);
            let w = if on { vp.w / 2.0 } else { 14.0 * s };
            let r = R::new(if at == Side::Left { 0.0 } else { vp.w - w }, 0.0, w, vp.h).inset(5.0 * s);
            g.fill(&r, 14.0 * s, a(t.accent, if on { 0.28 } else { 0.5 }));
            if on {
                g.stroke(&r, 14.0 * s, 2.0 * s, a(t.accent, 0.95));
                let px = 24.0 * s;
                let text = if at == Side::Left { "Left half" } else { "Right half" };
                g.text(text, Font::Bold, px, r.center().x, r.center().y - px * 0.68, r.w, Align::Center, t.text);
            }
        }
        if self.dragging_card() && to.is_none() {
            return; // that has a label of its own
        }
        let title = self.world.windows().find(|w| w.1.hwnd == h).map_or("", |w| &w.1.title);
        let px = 15.0 * s;
        let w = (g.text_width(title, Font::Body, px) + 32.0 * s).clamp(120.0 * s, 340.0 * s);
        // Above the finger, which would cover it.
        let half = w / 2.0 + 10.0 * s;
        let r = R::centered(V2 { x: p.x.clamp(half, (vp.w - half).max(half)), y: p.y - 46.0 * s }, w, 40.0 * s);
        g.fill(&r, 11.0 * s, a(t.card_hi, 0.97));
        g.stroke(&r, 11.0 * s, 1.5 * s, a(t.accent, 0.8));
        g.text(title, Font::Body, px, r.center().x, r.center().y - px * 0.68, w - 24.0 * s, Align::Center, t.text);
    }
}

/// `x` from 0 to 1 across the screen.
fn side(x: f64) -> Option<Side> {
    match x {
        _ if x < EDGE => Some(Side::Left),
        _ if x > 1.0 - EDGE => Some(Side::Right),
        _ => None,
    }
}

/// Whether two views look the same, give or take this many pixels.
fn same_view(a: (V2, f64), b: (V2, f64), slack: f64) -> bool {
    (a.1 - b.1).abs() < 0.05 && a.0.dist(b.0) * b.1.exp() < slack
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_edges_split() {
        assert_eq!([0.01, 0.5, 0.99].map(side), [Some(Side::Left), None, Some(Side::Right)]);
    }

    #[test]
    fn only_the_view_one_is_in_counts_as_the_same() {
        let here = (V2 { x: 100.0, y: 50.0 }, 1.0);
        assert!(same_view(here, here, 40.0));
        assert!(same_view((V2 { x: 105.0, y: 50.0 }, 1.02), here, 40.0));
        // The block next to it, and the same block from further away.
        assert!(!same_view((V2 { x: 400.0, y: 50.0 }, 1.0), here, 40.0));
        assert!(!same_view((here.0, 0.8), here, 40.0));
    }
}
