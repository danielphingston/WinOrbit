//! Hit-testing blocks, and dragging and resizing them.
use std::sync::Arc;

use orbit_core::layout::{place, Grip, TITLE_H};
use orbit_core::{Config, R, V2};

use super::Map;
use crate::ui::hud::Action;
use crate::ui::photo_viewer::PhotoAct;
use crate::ui::world::HUB;

/// Above this share of its radius the circle can be taken and moved.
pub const HUB_TOP: f64 = 0.74;

/// A block in the user's hand.
pub(super) struct Hold {
    pub(super) id: Arc<str>,
    /// Its place when it was taken.
    from: R,
    grip: Grip,
    /// Where the cursor took it, in world units.
    at: V2,
    /// Lines it currently snaps to, in world units.
    pub(super) lines: [Option<f64>; 2],
}

impl Map {
    /// The block at this point and what dragging there does to it. `None` close up, where
    /// dragging always pans.
    fn block_at(&self, p: V2) -> Option<(Arc<str>, Option<Grip>)> {
        let small = |r: &R| r.w < self.vp.w * 0.95 && r.h < self.vp.h * 0.9;
        if self.palette.open {
            return None;
        }
        // Fingers need wider edges.
        let wide = if self.touch { 2.0 } else { 1.0 };
        let out = 5.0 * wide * self.s;
        for c in self.world.clusters.iter().rev() {
            let r = self.cam.to_screen(c.place.get());
            if !r.inset(-out).contains(p) {
                continue;
            }
            // Edges are easier to hit near a corner, where both directions apply.
            let side = |a: f64, b: f64, v: f64, d: f64| if v < a + d { -1 } else { (v > b - d) as i8 };
            let edge = |d: f64| (side(r.x, r.right(), p.x, d), side(r.y, r.bottom(), p.y, d));
            let mut grip = edge(7.0 * wide * self.s);
            if grip != (0, 0) {
                let wide = edge(20.0 * wide * self.s);
                grip = (if grip.0 != 0 { grip.0 } else { wide.0 }, if grip.1 != 0 { grip.1 } else { wide.1 });
            }
            let grip = match grip {
                (0, 0) if p.y < r.y + TITLE_H * self.cam.zoom() => Some(Grip::Move),
                (0, 0) => None,
                (x, y) => Some(Grip::Edge(x, y)),
            };
            return small(&r).then(|| (c.id.clone(), grip));
        }
        let r = self.cam.to_screen(self.world.hub.get());
        let d = p.dist(r.center());
        if !small(&r) || d > r.w / 2.0 + out {
            return None;
        }
        // Round, so its rim resizes it in every direction. It moves by its top, like the others.
        let grip = if d > r.w / 2.0 - 9.0 * self.s {
            Some(Grip::Edge(1, 1))
        } else {
            (p.y < r.center().y - r.w / 2.0 * HUB_TOP).then_some(Grip::Move)
        };
        Some((HUB.into(), grip))
    }

    /// True when `p` sits over a clickable button/control that should show a hand cursor and not drag a block.
    pub fn over_button(&self, p: V2) -> bool {
        let Some(h) = self.hit(p) else { return false };
        matches!(
            h.act,
            Action::AddPinMenu(_)
                | Action::Home
                | Action::Back
                | Action::Options
                | Action::Search
                | Action::Power
                | Action::MenuRow(..)
                | Action::Widget(_)
                | Action::Terminal(_)
                | Action::ViewPhoto(_)
                | Action::OpenExternal(_)
                | Action::Wing(_)
                | Action::Tray(crate::ui::tray_popup::TrayAct::Click(..))
        ) || matches!(&h.act, Action::Photo(act) if !matches!(act, PhotoAct::Body | PhotoAct::Backdrop)) || (h.thing.is_none() && matches!(h.act, Action::Open(_) | Action::Run(_) | Action::Fly(_)))
    }

    /// What dragging at this point would do, for the mouse pointer.
    pub fn grip(&self, p: V2) -> Option<Grip> {
        match &self.hold {
            Some(h) => Some(h.grip),
            None if self.over_hud(p) || self.over_button(p) => None,
            None => self.block_at(p)?.1,
        }
    }

    /// Id of the block at this point, if it is seen as a whole.
    pub fn block(&self, p: V2) -> Option<Arc<str>> {
        self.block_at(p).map(|b| b.0)
    }

    /// Takes the block at this point, if there is one to take.
    pub fn take(&mut self, p: V2) -> bool {
        if self.over_hud(p) || self.over_button(p) {
            return false;
        }
        self.take_by(p, None)
    }

    /// `middle` is what happens to a block that is taken where a mouse would pan.
    pub(super) fn take_by(&mut self, p: V2, middle: Option<Grip>) -> bool {
        let Some((id, grip)) = self.block_at(p) else { return false };
        let Some(grip) = grip.or(middle) else { return false };
        let Some(from) = self.block_rect(&id) else { return false };
        self.hold = Some(Hold { id, from, grip, at: self.cam.point_to_world(p), lines: [None; 2] });
        true
    }

    fn block_rect(&self, id: &str) -> Option<R> {
        self.world.blocks().find(|b| b.0 == id).map(|b| b.1)
    }

    pub fn holding(&self) -> bool {
        self.hold.is_some()
    }

    /// Moves the held block, or its edge, to where the cursor has gone since it was taken.
    pub fn carry(&mut self, by: V2, snap: bool) {
        let Some(h) = &mut self.hold else { return };
        let z = self.cam.zoom();
        let (dx, dy) = (by.x / z, by.y / z);
        let f = h.from;
        let others: Vec<R> = self.world.blocks().filter(|b| b.0 != &*h.id).map(|b| b.1).collect();
        let reach = snap.then_some(12.0 * self.s / z);
        let b = self.world.bounds;
        let bounds = match crate::ui::widgets::widget_id_of(&h.id).and_then(|id| self.cfg.widget(id)) {
            Some(w) => R::new(if w.side == orbit_core::Side::Left { b.x - b.w } else { b.right() }, b.y, b.w, b.h),
            None => b,
        };
        let (to, lines) = match h.grip {
            Grip::Edge(..) if &*h.id == HUB => {
                let d = 2.0 * f.center().dist(V2 { x: h.at.x + dx, y: h.at.y + dy });
                let d = d.clamp(150.0, b.h * 0.8);
                (place(R::centered(f.center(), d, d), Grip::Move, &[], b, None).0, [None; 2])
            }
            Grip::Move => place(R::new(f.x + dx, f.y + dy, f.w, f.h), h.grip, &others, bounds, reach),
            Grip::Edge(ex, ey) => {
                let pull = |e: i8, at: f64, len: f64, d: f64| match e {
                    0 => (at, len),
                    1.. => (at, len + d),
                    _ => (at + d, len - d),
                };
                let (x, y) = (pull(ex, f.x, f.w, dx), pull(ey, f.y, f.h, dy));
                place(R::new(x.0, y.0, x.1, y.1), h.grip, &others, bounds, reach)
            }
        };
        h.lines = lines;
        let (id, resized) = (h.id.clone(), h.grip != Grip::Move);
        self.world.held = Some((id.clone(), to));
        if resized {
            self.resync();
        } else {
            self.world.carry(&id, to, snap);
        }
    }

    /// The config with a block made larger or smaller around its middle.
    pub fn scale_block(&self, id: &str, k: f64) -> Option<Config> {
        let r = self.block_rect(id)?;
        let (r, _) = place(R::centered(r.center(), r.w * k, r.h * k), Grip::Move, &[], self.world.bounds, None);
        let mut cfg = self.cfg.clone();
        cfg.place(id, r, self.world.upright);
        Some(cfg)
    }

    /// Lets go. Returns the config with the block's new place, or puts it back.
    pub fn drop_block(&mut self, keep: bool) -> Option<Config> {
        self.hold = None;
        let (id, r) = self.world.held.take()?;
        if !keep {
            self.resync();
            return None;
        }
        let mut cfg = self.cfg.clone();
        cfg.place(&id, r, self.world.upright);
        Some(cfg)
    }
}
