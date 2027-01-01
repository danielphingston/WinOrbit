//! Camera views of what is on screen: aiming, stepping in and out, flying to things, hit-testing.
use orbit_core::{R, V2};

use super::Map;
use crate::ui::cards::Hit;
use crate::ui::world::Thing;

/// How much of the view a group or a folder takes, so that what is around it stays in sight and one can go on from there.
const ROOMY: f64 = 0.75;
/// The same for a group that is nearly as large as home, which would otherwise hardly come closer.
const TIGHT: f64 = 0.93;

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

    /// Glides on to the next view in the direction of travel, or back if it was hardly left.
    pub fn settle_view(&mut self, p: V2, inward: bool) {
        let v = self.views(p);
        let levels: Vec<f64> = v.iter().map(|f| f.1).collect();
        self.cam.fly(v[next_level(&levels, self.cam.lz, inward)]);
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

    /// Topmost cluster hit containing `p`, even when a widget control sits above it.
    pub fn cluster_at(&self, p: V2) -> Option<std::sync::Arc<str>> {
        self.hits.iter().rev().find_map(|h| match &h.thing {
            Some(Thing::Cluster(id)) if h.rect.contains(p) => Some(id.clone()),
            _ => None,
        })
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
        let r = self.world.picture_of(thing).unwrap_or(self.cam.to_world(r));
        self.cam.max_lz = self.cam.framing(r, fill).1.max(self.cam.home_lz() + 0.5);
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

    /// A window on a workspace is never shown alone, but with all that is around it.
    pub fn framing_of(&self, t: &Thing, r: R) -> (V2, f64) {
        if let Some(all) = self.world.picture_of(t) {
            return self.cam.framing(all, 0.86);
        }
        if !matches!(t, Thing::Cluster(_) | Thing::Shelf(_) | Thing::Folder(_)) {
            return self.cam.framing(r, 0.86);
        }
        let ((c, roomy), (_, tight)) = (self.cam.framing(r, ROOMY), self.cam.framing(r, TIGHT));
        (c, closer(roomy, tight, self.cam.home_lz()))
    }

    /// When zoomed into one group, returns another group's `(Thing, world_rect)` if `p` falls inside that other group.
    /// Clicking outside the active group then jumps cleanly to the other group instead of launching a tiny card inside it.
    pub fn other_group_at(&self, p: V2) -> Option<(Thing, R)> {
        if self.at_home() || self.over_hud(p) || self.over_button(p) {
            return None;
        }
        let cur = self.world.clusters.iter().find(|c| {
            let sr = self.cam.to_screen(c.place.get());
            sr.contains(self.vp.center()) && (sr.w > self.vp.w * 0.55 || sr.h > self.vp.h * 0.55)
        });
        let cur_id = cur.map(|c| &c.id);
        for c in self.world.clusters.iter().rev() {
            if Some(&c.id) == cur_id {
                continue;
            }
            let sr = self.cam.to_screen(c.place.get());
            if sr.contains(p) && (sr.w < self.vp.w * 0.78 || sr.h < self.vp.h * 0.78) {
                return Some((Thing::Cluster(c.id.clone()), c.place.get()));
            }
        }
        None
    }
}

/// The roomy zoom, or as much of the tight one as it takes to be closer than home.
fn closer(roomy: f64, tight: f64, home: f64) -> f64 {
    roomy.max(tight.min(home + 0.25))
}

/// Which of these zoom levels, from far to near, to come to rest at. A single notch of the wheel has to be enough to get on,
/// however far apart they are: it goes a fifth of the way to the workspaces.
fn next_level(levels: &[f64], here: f64, inward: bool) -> usize {
    let above = levels.iter().position(|l| *l > here).unwrap_or(levels.len());
    if above == 0 || above == levels.len() {
        return above.min(levels.len() - 1);
    }
    let gone = (here - levels[above - 1]) / (levels[above] - levels[above - 1]);
    if gone >= if inward { 0.2 } else { 0.8 } { above } else { above - 1 }
}

#[cfg(test)]
mod tests {
    use super::{closer, next_level};

    #[test]
    fn a_group_leaves_room_around_it_unless_it_is_as_large_as_home() {
        assert_eq!(closer(1.0, 1.2, 0.0), 1.0);
        // As high as home: never further away than that.
        assert_eq!(closer(-0.25, -0.05, 0.0), -0.05);
        assert_eq!(closer(0.1, 0.3, 0.0), 0.25);
    }

    #[test]
    fn a_notch_of_the_wheel_is_enough() {
        let levels = [0.0, 1.0, 2.6];
        let at = |here, inward| next_level(&levels, here, inward);
        assert_eq!((at(1.4, true), at(1.1, true), at(2.2, false), at(2.5, false)), (2, 1, 1, 2));
        assert_eq!((at(-0.3, true), at(3.0, true), at(0.0, false)), (0, 2, 0));
    }
}
