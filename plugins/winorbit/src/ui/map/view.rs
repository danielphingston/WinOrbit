//! Camera views of what is on screen: aiming, stepping in and out, flying to things, hit-testing.
use orbit_core::{R, V2};

use super::Map;
use crate::ui::cards::Hit;
use crate::ui::world::Thing;

impl Map {
    /// At home or on the way there, with no search open.
    pub fn at_home(&self) -> bool {
        let ((c, lz), (home, home_lz)) = (self.cam.destination(), self.cam.home());
        !self.palette.open && (lz - home_lz).abs() < 0.05 && c.dist(home) * home_lz.exp() < 40.0 * self.s
    }

    /// Where on screen the thing is now that the resting cursor was put on. Gliding to a view
    /// moves the map under the cursor, and further scrolling should still go to the same thing.
    pub fn aimed(&mut self, p: V2) -> V2 {
        let world = match self.aim {
            Some((at, world)) if at.dist(p) < 3.0 => world,
            _ => self.cam.point_to_world(p),
        };
        let now = self.cam.to_screen(R::new(world.x, world.y, 0.0, 0.0));
        let now = V2 { x: now.x, y: now.y };
        // Panned out of sight: start over.
        let seen = self.vp.contains(now);
        self.aim = Some((p, if seen { world } else { self.cam.point_to_world(p) }));
        if seen { now } else { p }
    }

    /// Every view at this point, from home to the innermost card, as camera positions.
    fn views(&self, p: V2) -> Vec<(V2, f64)> {
        let mut out = vec![self.cam.home()];
        for h in self.hits.iter().filter(|h| h.rect.contains(p)) {
            let Some(t) = &h.thing else { continue };
            let f = self.framing_of(t, self.cam.to_world(h.rect));
            if f.1 > out[out.len() - 1].1 + 0.12 {
                out.push(f);
            }
        }
        out
    }

    /// Goes one view in or out. False if there is none.
    pub fn step_view(&mut self, p: V2, inward: bool) -> bool {
        let here = self.cam.destination().1;
        let v = self.views(p);
        let to = if inward { v.iter().find(|f| f.1 > here + 0.1) } else { v.iter().rfind(|f| f.1 < here - 0.1) };
        match to {
            Some(&f) => self.cam.fly(f),
            None => return false,
        }
        true
    }

    /// Glides to the nearest view, preferring those in the direction of travel.
    pub fn settle_view(&mut self, p: V2, inward: bool) {
        let here = self.cam.lz;
        let far = |f: &(V2, f64)| (f.1 - here).abs() + if (f.1 < here) == inward { 0.35 } else { 0.0 };
        if let Some(f) = self.views(p).into_iter().min_by(|a, b| far(a).total_cmp(&far(b))) {
            self.cam.fly(f);
        }
    }

    /// What is under this point, if it can be opened and there is nothing left to zoom into.
    pub fn filling(&self, p: V2) -> Option<Thing> {
        let h = self.hits.iter().rev().find(|h| h.rect.contains(p) && h.thing.is_some())?;
        let t = h.thing.as_ref().filter(|t| matches!(t, Thing::App(_) | Thing::Game(_) | Thing::Link(_) | Thing::File(_)))?;
        let there = self.cam.destination().1 > self.framing_of(t, self.cam.to_world(h.rect)).1 - 0.05;
        there.then(|| t.clone())
    }

    /// Topmost hit under a point; HUD first.
    pub fn hit(&self, p: V2) -> Option<&Hit> {
        let find = |v: &'_ [Hit]| v.iter().rposition(|h| h.rect.contains(p));
        find(&self.hud_hits).map(|i| &self.hud_hits[i]).or_else(|| find(&self.hits).map(|i| &self.hits[i]))
    }

    pub fn over_hud(&self, p: V2) -> bool {
        self.hud_hits.iter().any(|h| h.rect.contains(p))
    }

    /// Lets the wheel go as deep as whatever is under the cursor still has something to show.
    pub fn limit_zoom(&mut self, p: V2) {
        let hit = self.hits.iter().rev().find(|h| h.rect.contains(p) && h.thing.is_some());
        let Some((r, thing)) = hit.and_then(|h| Some((h.rect, h.thing.as_ref()?))) else {
            self.cam.max_lz = self.cam.home_lz() + 2.5;
            return;
        };
        let fill = if matches!(thing, Thing::Folder(_)) { 1.6 } else { 1.05 };
        self.cam.max_lz = self.cam.framing(self.cam.to_world(r), fill).1.max(self.cam.home_lz() + 0.5);
    }

    /// Flies to a thing already on screen (at any depth) or known to the world. If it is
    /// highlighted, to the highlighted one: a file can be in several places.
    pub fn fly_to(&mut self, t: &Thing) -> bool {
        let on_screen = self.hits.iter().rev().find(|h| h.thing.as_ref() == Some(t)).map(|h| self.cam.to_world(h.rect));
        let focused = self.focused().filter(|f| f.0 == *t).map(|f| f.1);
        let Some(r) = focused.or(self.world.rect_of(t)).or(on_screen) else { return false };
        self.fly_to_rect(t, r);
        true
    }

    /// Flies to one particular appearance of a thing, given in world units.
    pub fn fly_to_rect(&mut self, t: &Thing, r: R) {
        self.cam.fly(self.framing_of(t, r));
    }

    pub fn framing_of(&self, t: &Thing, r: R) -> (V2, f64) {
        let fill = if matches!(t, Thing::Cluster(_) | Thing::Shelf(_)) { 0.93 } else { 0.86 };
        self.cam.framing(r, fill)
    }
}
