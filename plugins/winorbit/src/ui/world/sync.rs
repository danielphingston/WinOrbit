//! Turning the blocks into clusters on the map and placing them.
use orbit_core::layout::{arrange, Ask};
use orbit_core::{Config, SpringRect, R};

use super::{blocks, Cluster, Sources, World, HUB};

impl World {
    /// Rebuilds goals from the data; what is on screen springs towards them.
    pub fn sync(&mut self, cfg: &Config, src: &Sources, now: i64) {
        let want = blocks::all(cfg, src, &self.home, now);
        let asks: Vec<Ask> = want.iter().map(|b| b.ask).collect();
        let plan = arrange(cfg.view, self.aspect, &asks);
        self.bounds = plan.world;
        let held = self.held.clone();
        let placed = |id: &str, r: R| match &held {
            Some((h, to)) if **h == *id => *to,
            _ => cfg.place_of(id).unwrap_or(r),
        };
        self.hub_goal = placed(HUB, plan.hub);
        if self.hub.get().w == 0.0 {
            self.hub = SpringRect::at(plan.hub);
        }
        let mut old = std::mem::take(&mut self.clusters);
        for (b, goal) in want.into_iter().zip(plan.clusters) {
            let goal = placed(&b.id, goal);
            let mut c = match old.iter().position(|c| c.id == b.id) {
                Some(i) => old.swap_remove(i),
                None => Cluster {
                    id: b.id,
                    title: String::new(),
                    note: String::new(),
                    hint: b.hint,
                    fill: b.fill,
                    place: SpringRect::at(goal),
                    goal,
                    shelves: vec![],
                    items: vec![],
                },
            };
            (c.title, c.note, c.fill, c.goal) = (b.title, b.note, b.fill, goal);
            c.sync_items(b.specs);
            self.clusters.push(c);
        }
    }
}
