//! Turning the blocks into clusters on the map and placing them.
use orbit_core::layout::{arrange, arrange_upright, Ask};
use orbit_core::{Config, SpringRect, R};

use super::blocks::{self, Block};
use super::{Cluster, Fill, Sources, World, HUB, WINDOWS};

impl World {
    /// Rebuilds goals from the data; what is on screen springs towards them.
    pub fn sync(&mut self, cfg: &Config, src: &Sources, now: i64) {
        let all = blocks::all(cfg, src, &self.home, now);
        let fixed = |b: &Block| *b.id == *WINDOWS || matches!(b.fill, Fill::Single | Fill::Widget);
        self.optional = all.iter().filter(|b| !fixed(b)).map(|b| (b.id.clone(), b.title.clone())).collect();
        let (mut want, gone): (Vec<_>, Vec<_>) = all.into_iter().partition(|b| fixed(b) || cfg.shows(&b.id));
        self.away = gone.into_iter().flat_map(|b| b.specs.into_iter().chain(b.away)).collect();
        self.away.extend(want.iter_mut().flat_map(|b| std::mem::take(&mut b.away)));
        let asks: Vec<Ask> = want.iter().map(|b| b.ask).collect();
        let plan = if self.upright { arrange_upright(self.aspect, &asks) } else { arrange(cfg.view, self.aspect, &asks) };
        self.bounds = plan.world;
        let held = self.held.clone();
        let placed = |id: &str, r: R| match &held {
            Some((h, to)) if **h == *id => *to,
            _ => cfg.place_of(id, self.upright).unwrap_or(r),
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

#[cfg(test)]
mod tests {
    use super::super::{Thing, GAMES};
    use super::*;
    use crate::data::steam::{Game, Library, Shelf};

    #[test]
    fn what_is_put_away_is_still_found() {
        let game = |id| Game { id, name: format!("Game {id}"), bytes: 1, minutes: 0, last_played: 0, cover: None, hero: None, shortcut: false };
        let shelf = |title: &str, games: Vec<usize>| Shelf { title: title.into(), games };
        let shelves = vec![shelf("Installed", vec![0]), shelf("Later", vec![0, 1])];
        let src = Sources { library: Library { games: vec![game(1), game(2)], shelves }, ..Default::default() };
        let mut cfg = Config::default();
        let mut w = World::new(1.78);
        let mut look = |cfg: &Config| {
            w.sync(cfg, &src, 0);
            let shelves: Vec<String> = w.clusters.iter().flat_map(|c| &c.shelves).map(|s| s.id.to_string()).collect();
            let known = w.specs().filter(|s| s.thing == Thing::Game(2)).count();
            (shelves, w.cluster_rect(GAMES).is_some(), known, w.optional.iter().any(|b| *b.0 == *GAMES))
        };
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(look(&cfg), (ids(&["0:Installed", "1:Later"]), true, 1, true));
        cfg.show_games("Installed", false);
        assert_eq!(look(&cfg), (ids(&["1:Later"]), true, 1, true));
        cfg.show_games("Later", false);
        assert_eq!(look(&cfg), (vec![], true, 1, true));
        cfg.show_block(GAMES, false);
        assert_eq!(look(&cfg), (vec![], false, 1, true));
        // never the windows
        cfg.show_block(WINDOWS, false);
        look(&cfg);
        assert!(w.cluster_rect(WINDOWS).is_some());
    }
}
