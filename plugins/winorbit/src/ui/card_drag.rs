//! Dragging any card (app, folder, file, window, or existing pin) onto Pinned or a pin group.
use std::sync::Arc;

use orbit_core::{Pin, R, V2};

use super::a;
use super::map::Map;
use super::palette;
use super::pin_menu::{group_label, pin_group_of};
use super::world::{Body, Spec, Thing};
use crate::sys::gfx::{Align, Font, Gfx};

/// An item card currently being dragged toward a pin group.
pub struct CardDrag {
    pub pin: Pin,
    /// `Some(group)` if the drag started from an existing pin in `group`; `None` if pinning a new item.
    pub from_group: Option<Option<String>>,
    /// Screen position of the pointer or finger.
    pub at: V2,
    /// Currently hovered pin-block destination (`None` = not over a pin block; `Some(None)` = Pinned; `Some(Some(g))` = group `g`).
    pub target: Option<Option<Arc<str>>>,
}

impl CardDrag {
    /// Returns `Some(true)` if `cluster_id` is the hovered drop target, `Some(false)` if it is another valid pin target.
    pub fn drop_highlight(&self, cluster_id: &str) -> Option<bool> {
        let mine = pin_group_of(cluster_id)?;
        let active = self.target.as_ref().is_some_and(|t| t == &mine);
        Some(active)
    }
}

impl Map {
    /// True if any pin block (`pinned` or `group:*`) is currently visible on screen.
    pub fn has_visible_pin_target(&self) -> bool {
        self.world.clusters.iter().any(|c| {
            pin_group_of(&c.id).is_some() && self.cam.to_screen(c.place.get()).intersects(&self.vp)
        })
    }

    /// Starts dragging a pinnable card at `p` if it is small enough (not zoomed full-screen) and a pin block is visible.
    pub fn begin_card_drag(&mut self, p: V2) -> bool {
        if self.palette.open || self.menu.open || !self.has_visible_pin_target() {
            return false;
        }
        let Some((t, r)) = self.hit(p).and_then(|h| Some((h.thing.clone()?, h.rect))) else { return false };
        if matches!(t, Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)) || r.w > self.vp.w * 0.48 || r.h > self.vp.h * 0.48 {
            return false;
        }
        let spec = self.spec_for(&t);
        let Some(spec) = spec else { return false };
        let Some(pin) = palette::pin_of(&spec, &self.src.apps) else { return false };
        let from_group = self.pin_block_at(p).map(|g| g.map(|s| s.to_string()));
        self.card_drag = Some(CardDrag { pin, from_group, at: p, target: None });
        self.move_card_drag(p);
        true
    }

    /// Updates the dragged card's screen position and active drop target.
    pub fn move_card_drag(&mut self, p: V2) {
        let target = self.pin_block_at(p);
        if let Some(d) = &mut self.card_drag {
            d.at = p;
            d.target = target;
        }
    }

    pub fn dragging_card(&self) -> bool {
        self.card_drag.is_some()
    }

    pub fn cancel_card_drag(&mut self) {
        self.card_drag = None;
    }

    /// Finishes the drag. Returns `Some((pin, from_group, dest_group))` when dropped on a pin block.
    pub fn finish_card_drag(&mut self) -> Option<(Pin, Option<Option<String>>, Option<Arc<str>>)> {
        let d = self.card_drag.take()?;
        let dest = d.target?;
        Some((d.pin, d.from_group, dest))
    }

    /// The pin block (`Some(None)` = Pinned, `Some(Some(name))` = group) containing `p` with a generous hit margin.
    pub fn pin_block_at(&self, p: V2) -> Option<Option<Arc<str>>> {
        let pad = 10.0 * self.s;
        for c in self.world.clusters.iter().rev() {
            let Some(group) = pin_group_of(&c.id) else { continue };
            if self.cam.to_screen(c.place.get()).inset(-pad).contains(p) {
                return Some(group);
            }
        }
        None
    }

    pub(crate) fn spec_for(&self, t: &Thing) -> Option<Spec> {
        self.world.items().find(|i| i.spec.thing == *t).map(|i| i.spec.clone()).or_else(|| match t {
            Thing::Folder(path) | Thing::File(path) => Some(Spec {
                title: path.rsplit('\\').next().unwrap_or(path).into(),
                thing: t.clone(),
                sub: String::new(),
                icon: None,
                body: Body::Link,
                shelf: None,
            }),
            _ => None,
        })
    }

    /// Draws the floating drag preview pill on the HUD layer so it stays above DWM window previews.
    pub fn draw_card_drag_hud(&mut self, g: &mut Gfx) {
        let Some(d) = &self.card_drag else { return };
        let (s, t) = (self.ui(), self.theme_now());
        let action = match (&d.target, &d.from_group) {
            (Some(dest), Some(_)) => format!("Move to {}", group_label(dest.as_deref())),
            (Some(dest), None) => format!("Pin to {}", group_label(dest.as_deref())),
            (None, _) => "Drop on Pinned or a pin group".into(),
        };
        let px = 14.0 * s;
        let sub_px = 11.5 * s;
        let w = g.text_width(&d.pin.title, Font::Bold, px).max(g.text_width(&action, Font::Body, sub_px)).clamp(150.0 * s, 320.0 * s) + 28.0 * s;
        let h = 48.0 * s;
        let x = (d.at.x - w / 2.0).clamp(10.0 * s, (self.vp.w - w - 10.0 * s).max(10.0 * s));
        let y = (d.at.y - h - 14.0 * s).max(10.0 * s);
        let r = R::new(x, y, w, h);
        let over = d.target.is_some();
        g.fill(&r.inset(-2.0 * s), 12.0 * s, a(t.bg, 0.45));
        g.fill(&r, 10.0 * s, a(t.card_hi, 0.96));
        g.stroke(&r, 10.0 * s, if over { 2.0 * s } else { 1.2 * s }, a(if over { t.accent } else { t.border }, 0.95));
        g.text(&d.pin.title, Font::Bold, px, r.x + 14.0 * s, r.y + 8.0 * s, w - 28.0 * s, Align::Left, t.text);
        g.text(&action, Font::Body, sub_px, r.x + 14.0 * s, r.y + 27.0 * s, w - 28.0 * s, Align::Left, if over { t.accent } else { t.muted });
    }
}
