//! Moving the highlight from card to card without a mouse. It stays among the cards of one
//! folder, shelf or block, and leaves it only where nothing follows in that direction.
use orbit_core::{R, V2};

use super::Map;
use crate::ui::hud::Action;
use crate::ui::world::Thing;

/// One appearance of a thing on the map. The same file can be in a folder and among the recent ones.
#[derive(Debug, Clone)]
struct Place {
    thing: Thing,
    /// In world units.
    rect: R,
    /// The place this one is in: a folder, shelf or block.
    inside: Option<usize>,
}

impl Place {
    /// Shelves and blocks hold cards but are none.
    fn card(&self) -> bool {
        !matches!(self.thing, Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_))
    }
}

/// Fills enough of the view to be what the user is looking into.
fn fills(r: &R, view: &R) -> bool {
    r.contains(view.center()) && (r.w > view.w * 0.5 || r.h > view.h * 0.6)
}

/// The card that follows in a direction. Without a direction, the closest one.
fn nearest(all: &[Place], from: V2, dir: V2, among: impl Fn(usize, &Place) -> bool) -> Option<usize> {
    let cost = |r: &R| {
        let c = r.center();
        let (x, y) = (c.x - from.x, c.y - from.y);
        if dir == V2::default() {
            return Some(x.hypot(y));
        }
        let along = x * dir.x + y * dir.y;
        let across = (x * dir.y).abs() + (y * dir.x).abs();
        // Cards of one row are not exactly level while they move.
        (along > r.w.min(r.h) * 0.1).then_some(along + across * 2.5)
    };
    let cards = all.iter().enumerate().filter(|(i, p)| p.card() && among(*i, p));
    cards.filter_map(|(i, p)| Some((cost(&p.rect)?, i))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// Where the highlight goes from `start`, or from the middle of the view.
fn next(all: &[Place], start: Option<usize>, dir: V2, view: &R) -> Option<usize> {
    let start = start.filter(|&i| all[i].card() && all[i].rect.intersects(view));
    let looking_into = start.or_else(|| all.iter().rposition(|p| p.card() && fills(&p.rect, view)));
    if let Some(i) = looking_into.filter(|&i| fills(&all[i].rect, view)) {
        if let Some(first) = all.iter().position(|p| p.inside == Some(i)) {
            return Some(first);
        }
    }
    let Some(mut at) = start else {
        return nearest(all, view.center(), dir, |_, p| p.rect.intersects(view));
    };
    loop {
        let (from, inside) = (all[at].rect.center(), all[at].inside);
        let folder = inside.filter(|&i| all[i].card());
        let sibling = |i: usize, p: &Place| i != at && p.inside == inside;
        // Sideways a folder is read like text: after the end of a row comes the next row.
        let found = match (folder, dir.x) {
            (Some(_), x) if x > 0.0 => (at + 1..all.len()).find(|&i| sibling(i, &all[i])),
            (Some(_), x) if x < 0.0 => (0..at).rev().find(|&i| sibling(i, &all[i])),
            _ => nearest(all, from, dir, sibling),
        };
        if found.is_some() {
            return found;
        }
        match folder {
            Some(folder) => at = folder,
            // Out of the block, to the cards of the others.
            None => return nearest(all, from, dir, |i, p| i != at && !p.inside.is_some_and(|k| all[k].card())),
        }
    }
}

impl Map {
    /// The view once the camera has arrived, so that quick steps add up.
    fn coming_view(&self) -> R {
        let (c, lz) = self.cam.destination();
        R::centered(c, self.vp.w / lz.exp(), self.vp.h / lz.exp())
    }

    fn places(&self) -> Vec<Place> {
        let seen = 24.0 / self.cam.destination().1.exp();
        let mut out: Vec<Place> = vec![];
        for c in &self.world.clusters {
            let block = out.len();
            out.push(Place { thing: Thing::Cluster(c.id.clone()), rect: c.goal, inside: None });
            out.extend(c.shelves.iter().map(|s| Place { thing: Thing::Shelf(s.id.clone()), rect: s.goal, inside: Some(block) }));
            for i in c.items.iter().filter(|i| i.goal.w > seen) {
                let shelf = i.spec.shelf.as_ref().and_then(|id| c.shelves.iter().position(|s| s.id == *id));
                let inside = Some(shelf.map_or(block, |k| block + 1 + k));
                out.push(Place { thing: i.spec.thing.clone(), rect: i.goal, inside });
            }
        }
        // What folders contain is only known from drawing them. Each comes after its folder.
        let mut folders: Vec<(R, usize)> = vec![];
        for h in self.hits.iter().filter(|h| matches!(h.act, Action::Primary(_))) {
            let Some(t @ (Thing::Folder(_) | Thing::File(_))) = &h.thing else { continue };
            let r = self.cam.to_world(h.rect);
            let folder = folders.iter().rev().find(|(f, _)| f.w > r.w && f.contains(r.center())).map(|f| f.1);
            let at = match folder {
                Some(_) if r.w <= seen => continue,
                Some(_) => {
                    out.push(Place { thing: t.clone(), rect: r, inside: folder });
                    out.len() - 1
                }
                None => match appearance(&out, t, r.center()) {
                    Some(i) => i,
                    None => continue,
                },
            };
            if matches!(t, Thing::Folder(_)) {
                folders.push((r, at));
            }
        }
        out
    }

    fn focus_in(&self, all: &[Place]) -> Option<usize> {
        let t = self.hover.as_ref()?;
        let near = self.picked.as_ref().filter(|p| p.0 == *t).map_or(self.coming_view().center(), |p| p.1);
        appearance(all, t, near)
    }

    /// The highlighted card or block and where exactly it is, in world units.
    pub fn focused(&self) -> Option<(Thing, R)> {
        let all = self.places();
        self.focus_in(&all).map(|i| (all[i].thing.clone(), all[i].rect))
    }

    /// Whether the highlighted card fills most of the view.
    pub fn focus_fills(&self) -> bool {
        self.focused().is_some_and(|(_, r)| r.h > self.coming_view().h * 0.6)
    }

    /// Highlights this appearance of a thing, in world units.
    pub fn pick(&mut self, thing: Option<Thing>, r: R) {
        self.picked = thing.clone().map(|t| (t, r.center()));
        self.hover = thing;
    }

    /// Moves the highlight. (0, 0) starts with the card closest to the middle. The view follows:
    /// from a card that fills it to the next one, otherwise only as far as needed to see it.
    pub fn step_focus(&mut self, dx: f64, dy: f64) {
        let (all, view) = (self.places(), self.coming_view());
        let start = self.focus_in(&all);
        let Some(to) = next(&all, start, V2 { x: dx, y: dy }, &view) else { return };
        let Place { thing, rect, .. } = all[to].clone();
        let filled = start.is_some_and(|i| all[i].card() && fills(&all[i].rect, &view)) && all[to].inside != start;
        self.pick(Some(thing.clone()), rect);
        let room = view.inset(view.h * 0.05);
        if filled || rect.w > room.w || rect.h > room.h {
            return self.fly_to_rect(&thing, rect);
        }
        let shift = |a: f64, b: f64, lo: f64, hi: f64| (a - lo).min(0.0) + (b - hi).max(0.0);
        let by = V2 { x: shift(rect.x, rect.right(), room.x, room.right()), y: shift(rect.y, rect.bottom(), room.y, room.bottom()) };
        if by != V2::default() {
            let (c, lz) = self.cam.destination();
            self.cam.fly((V2 { x: c.x + by.x, y: c.y + by.y }, lz));
        }
    }

    /// From a card in a folder that fills the view to the next one there. False if there is none.
    pub(super) fn step_in_folder(&mut self, d: isize) -> bool {
        let (all, view) = (self.places(), self.coming_view());
        let nested = |p: &Place| p.inside.is_some_and(|k| all[k].card());
        let Some(here) = all.iter().rposition(|p| nested(p) && fills(&p.rect, &view)) else { return false };
        let same: Vec<usize> = (0..all.len()).filter(|&i| all[i].inside == all[here].inside).collect();
        let at = same.iter().position(|&i| i == here).unwrap_or(0) as isize;
        let to = &all[same[(at + d).rem_euclid(same.len() as isize) as usize]];
        self.pick(Some(to.thing.clone()), to.rect);
        self.fly_to_rect(&to.thing, to.rect);
        true
    }
}

/// The appearance of a thing closest to a point.
fn appearance(all: &[Place], t: &Thing, near: V2) -> Option<usize> {
    let same = all.iter().enumerate().filter(|(_, p)| p.thing == *t);
    same.min_by(|a, b| a.1.rect.center().dist(near).total_cmp(&b.1.rect.center().dist(near))).map(|x| x.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: V2 = V2 { x: 1.0, y: 0.0 };
    const DOWN: V2 = V2 { x: 0.0, y: 1.0 };

    fn place(thing: Thing, r: [f64; 4], inside: Option<usize>) -> Place {
        Place { thing, rect: R::new(r[0], r[1], r[2], r[3]), inside }
    }

    /// A block with two folders side by side; the first shows four files in two rows.
    fn map() -> Vec<Place> {
        let file = |n: &str| Thing::File(n.into());
        vec![
            place(Thing::Cluster("pinned".into()), [0.0, 0.0, 210.0, 100.0], None),
            place(Thing::Folder("a".into()), [0.0, 0.0, 100.0, 100.0], Some(0)),
            place(Thing::Folder("b".into()), [110.0, 0.0, 100.0, 100.0], Some(0)),
            place(file("1"), [5.0, 20.0, 40.0, 30.0], Some(1)),
            place(file("2"), [55.0, 20.0, 40.0, 30.0], Some(1)),
            place(file("3"), [5.0, 60.0, 40.0, 30.0], Some(1)),
            place(file("4"), [55.0, 60.0, 40.0, 30.0], Some(1)),
            place(Thing::Cluster("recent".into()), [0.0, 110.0, 210.0, 50.0], None),
            place(file("1"), [60.0, 115.0, 40.0, 40.0], Some(7)),
        ]
    }

    #[test]
    fn arrows_stay_in_the_folder_until_it_ends() {
        let (m, view) = (map(), R::new(-5.0, -5.0, 110.0, 110.0));
        assert_eq!(next(&m, Some(3), RIGHT, &view), Some(4));
        assert_eq!(next(&m, Some(3), DOWN, &view), Some(5));
        // The next row follows the end of a row.
        assert_eq!(next(&m, Some(4), RIGHT, &view), Some(5));
        assert_eq!(next(&m, Some(5), V2 { x: -1.0, y: 0.0 }, &view), Some(4));
        // Nothing follows in the folder: on to the next folder, not to something closer by.
        assert_eq!(next(&m, Some(6), RIGHT, &view), Some(2));
        assert_eq!(next(&m, Some(6), DOWN, &view), Some(8));
    }

    #[test]
    fn arrows_do_not_enter_a_folder_from_outside() {
        let (m, home) = (map(), R::new(-200.0, -200.0, 700.0, 600.0));
        assert_eq!(next(&m, Some(1), RIGHT, &home), Some(2));
        assert_eq!(next(&m, Some(1), DOWN, &home), Some(8));
        // Looking into it, its first card comes first, also when nothing is highlighted yet.
        let inside = R::new(-5.0, -5.0, 110.0, 110.0);
        assert_eq!(next(&m, Some(1), DOWN, &inside), Some(3));
        assert_eq!(next(&m, Some(0), RIGHT, &inside), Some(3));
    }

    #[test]
    fn the_right_one_of_two_appearances_is_meant() {
        let m = map();
        let file = Thing::File("1".into());
        assert_eq!(appearance(&m, &file, V2 { x: 20.0, y: 30.0 }), Some(3));
        assert_eq!(appearance(&m, &file, V2 { x: 80.0, y: 130.0 }), Some(8));
    }
}
