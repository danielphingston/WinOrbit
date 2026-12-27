//! The selection: stepping between neighbours at the current depth, and up a level.
use orbit_core::R;

use super::Map;
use crate::ui::world::Thing;

/// Something with neighbours: a cluster, a shelf in it, or an item in it, by position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Spot {
    Cluster(usize),
    Shelf(usize, usize),
    Item(usize, usize),
}

impl Map {
    fn spot(&self, s: Spot) -> Option<(Thing, R)> {
        let c = |i: usize| self.world.clusters.get(i);
        match s {
            Spot::Cluster(i) => c(i).map(|c| (Thing::Cluster(c.id.clone()), c.goal)),
            Spot::Shelf(i, k) => c(i)?.shelves.get(k).map(|s| (Thing::Shelf(s.id.clone()), s.goal)),
            Spot::Item(i, k) => c(i)?.items.get(k).map(|x| (x.spec.thing.clone(), x.goal)),
        }
    }

    /// The deepest thing that currently fills most of the view.
    fn here(&self) -> Option<Spot> {
        let mid = self.vp.center();
        let fills = |r: R| {
            let s = self.cam.to_screen(r);
            s.contains(mid) && (s.w > self.vp.w * 0.5 || s.h > self.vp.h * 0.6)
        };
        let i = self.world.clusters.iter().position(|c| fills(c.goal))?;
        let c = &self.world.clusters[i];
        let item = c.items.iter().position(|x| fills(x.goal) && self.world.picture_of(&x.spec.thing).is_none()).map(|k| Spot::Item(i, k));
        let shelf = || c.shelves.iter().position(|s| fills(s.goal)).map(|k| Spot::Shelf(i, k));
        Some(item.or_else(shelf).unwrap_or(Spot::Cluster(i)))
    }

    /// Moves to the next or previous thing at the current depth: game to game, shelf to shelf,
    /// cluster to cluster, file to file in a folder.
    pub fn neighbour(&mut self, d: isize) {
        if self.step_in_folder(d) {
            return;
        }
        let last = self.stepped.filter(|s| s.1 == self.cam.destination()).map(|s| s.0);
        let here = last.or_else(|| self.here());
        let turn = |k: usize, n: usize| (k as isize + d).rem_euclid(n.max(1) as isize) as usize;
        let clusters = &self.world.clusters;
        let to = match here {
            None => Spot::Cluster(0),
            Some(Spot::Cluster(i)) => Spot::Cluster(turn(i, clusters.len())),
            Some(Spot::Shelf(i, k)) => Spot::Shelf(i, turn(k, clusters.get(i).map_or(0, |c| c.shelves.len()))),
            Some(Spot::Item(i, k)) => {
                let Some(items) = clusters.get(i).map(|c| &c.items) else { return };
                let shelf = items.get(k).and_then(|x| x.spec.shelf.clone());
                let same: Vec<usize> = (0..items.len()).filter(|&j| items[j].spec.shelf == shelf).collect();
                let at = same.iter().position(|&j| j == k).unwrap_or(0);
                Spot::Item(i, same.get(turn(at, same.len())).copied().unwrap_or(k))
            }
        };
        let Some((t, r)) = self.spot(to) else { return };
        self.pick(matches!(to, Spot::Item(..)).then(|| t.clone()), r);
        self.fly_to_rect(&t, r);
        self.stepped = Some((to, self.cam.destination()));
    }

    /// Zooms out one level. False when already at the top.
    pub fn up(&mut self) -> bool {
        if self.cam.lz < self.cam.home_lz() + 0.05 {
            return false;
        }
        // The innermost crumb is where we are; its parent is where we go.
        let here = self.cam.lz;
        let parent = self
            .crumbs
            .iter()
            .rev()
            .map(|c| self.cam.framing(c.world, 0.9))
            .find(|f| f.1 < here - 0.12);
        match parent {
            Some(f) => self.cam.fly(f),
            None => self.cam.fly_home(),
        }
        true
    }
}
