//! Whether the tiles are where they were sent, right after that and later on: programs take their time, have a smallest and a
//! largest size, which can change when they open a pane, and some move by themselves.
use orbit_wm::core::plan::{Placed, Plan};

use super::*;
use crate::sys::windows;

/// Windows stretches programs that know nothing of scaling, and rounds their places to whole pixels of theirs.
const SLACK: i32 = 4;

/// Is it at its place?
fn there(now: &Rect, to: &Rect) -> bool {
    (now.x - to.x).abs() <= SLACK && (now.y - to.y).abs() <= SLACK
}

fn fills(now: &Rect, to: &Rect) -> bool {
    (now.w - to.w).abs() <= SLACK && (now.h - to.h).abs() <= SLACK
}

impl App {
    /// The tiles on the screen, and where they really are.
    fn tiles(&self, plan: &Plan) -> Vec<(Placed, Rect)> {
        let ours = |p: &&Placed| !p.floating && !self.hidden.contains(&p.win) && !self.busy(p.win) && !self.model.full(p.win);
        plan.show.iter().filter(ours).filter_map(|p| Some((*p, windows::frame(p.win)?))).collect()
    }

    /// Shortly after windows were sent somewhere: sends again those that did not go, and learns which ones need more room.
    pub(super) fn settle(&mut self) {
        if self.paused || self.away || self.held.is_some() {
            return;
        }
        let plan = self.model.plan();
        let (mut late, mut news, mut wait) = (vec![], false, false);
        for (p, now) in self.tiles(&plan) {
            let before = self.seen.insert(p.win, now);
            if !there(&now, &p.rect) {
                late.push(p.win);
            } else if !fills(&now, &p.rect) && (before != Some(now) || !windows::answers(p.win)) {
                wait = true; // it may still be on its way to that size
            } else if !fills(&now, &p.rect) && self.retries > 0 && self.pushed.insert(p.win, (p.rect, now)) != Some((p.rect, now)) {
                late.push(p.win); // did it choose that size by itself, as players do for a video, or does it get no smaller?
            } else {
                if fills(&now, &p.rect) {
                    self.pushed.remove(&p.win);
                }
                news |= self.model.learn(p.win, [p.rect.w, p.rect.h], [now.w, now.h], SLACK);
            }
        }
        if !late.is_empty() && self.retries > 0 {
            let left = self.retries - 1;
            late.iter().for_each(|w| _ = self.sent.remove(w));
            self.apply(false);
            self.retries = left;
        } else if news {
            self.apply(false);
        }
        if wait && self.settle_waits < 10 {
            self.settle_waits += 1;
            unsafe { SetTimer(self.window, SETTLE, 150, None) };
        } else {
            self.settle_waits = 0;
        }
        self.fit_borders();
    }

    /// Borders go around what there is of a window, also where that is not the size of its tile.
    fn fit_borders(&mut self) {
        let plan = self.model.plan();
        self.odd = self.tiles(&plan).into_iter().filter(|(p, now)| !there(now, &p.rect) || !fills(now, &p.rect)).map(|t| t.0.win).collect();
        self.borders(&plan);
    }

    /// Looks whether a tile has left its place since. Each new place is dealt with once, so that nobody is fought for ever.
    pub(super) fn drifted_with(&mut self, plan: &Plan) {
        let tiles = self.tiles(plan);
        let off = |(p, now): &&(Placed, Rect)| !there(now, &p.rect) || !fills(now, &p.rect);
        if tiles.iter().filter(off).any(|(p, now)| self.seen.get(&p.win) != Some(now)) {
            self.retries = 2;
            self.settle_waits = 0;
            self.settle();
        } else if self.odd.iter().any(|w| tiles.iter().find(|t| t.0.win == *w).is_none_or(|(p, now)| there(now, &p.rect) && fills(now, &p.rect))) {
            self.fit_borders();
        }
    }
}
