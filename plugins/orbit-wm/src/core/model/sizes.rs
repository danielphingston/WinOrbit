//! How small windows get, and what happens when they are resized.
use super::*;
use crate::core::geom::{Axis, Dir};
use crate::core::tree::Amount;

/// Two sizes that are no further apart than this are the same one, measured twice.
const SURE: i32 = 8;

impl Model {
    /// A window that was told to be `told` large is `is` large: learns how small it gets. False if that is not news.
    pub fn learn(&mut self, win: Win, told: [i32; 2], is: [i32; 2], slack: i32) -> bool {
        let Some(k) = self.wins.get_mut(&win) else { return false };
        let before = k.min;
        for i in 0..2 {
            // larger than told: it goes no further. Smaller than we thought it could get: then it can
            if is[i] > told[i] + slack || is[i] + slack < k.min[i] {
                k.min[i] = is[i];
            }
        }
        let news = k.min != before;
        if news {
            self.keep_in_sight(Seek::Enter);
        }
        news
    }

    pub(super) fn resize(&mut self, win: Win, lifted: bool, dir: Dir, either: bool, px: i32, by: Amount) {
        if lifted {
            if let Some(k) = self.wins.get_mut(&win) {
                let across = matches!(dir, Dir::Left | Dir::Right);
                let len = if across { &mut k.rect.w } else { &mut k.rect.h };
                let new = len.saturating_add(px).clamp(80, 16_384);
                let grown = new - *len;
                *len = new;
                if !dir.forward() {
                    if across {
                        k.rect.x = k.rect.x.saturating_sub(grown);
                    } else {
                        k.rect.y = k.rect.y.saturating_sub(grown);
                    }
                }
            }
            return;
        }
        if !self.resize_tile(win, dir, by) && either {
            self.resize_tile(win, dir.back(), by);
        }
    }

    fn resize_tile(&mut self, win: Win, dir: Dir, by: Amount) -> bool {
        let Some(s) = self.space_of(win).and_then(|n| self.spaces.get(n)) else { return false };
        let (now, name) = (self.layout(s), self.space_of(win).unwrap_or_default().to_string());
        let grows = matches!(by, Amount::Percent(n) | Amount::Pixels(n) if n > 0);
        let Some(giving) = self.spaces.get_mut(&name).and_then(|s| s.tree.resize(win, dir, by, &now)) else { return false };
        debug_assert!(grows || giving.contains(&win));
        // those that are only seen as icons stay that
        for (w, _) in now.wins.iter().filter(|(w, _)| giving.contains(w)) {
            self.doubt(*w, dir.axis());
        }
        true
    }

    /// It has to get smaller: what is known of its smallest size may be wrong, as when it was only slow, and it would never be
    /// told to be smaller than that again. If it is right, it is learned anew, and then believed.
    fn doubt(&mut self, win: Win, axis: Axis) {
        let Some(k) = self.wins.get_mut(&win) else { return };
        let i = axis as usize;
        if (k.min[i] - k.tested[i]).abs() > SURE {
            (k.tested[i], k.min[i]) = (k.min[i], 0);
        }
    }

    /// Other screens: programs have other sizes there, and may have been measured halfway to them.
    pub(in crate::core) fn forget_sizes(&mut self) {
        self.wins.values_mut().for_each(|k| (k.min, k.tested) = ([0; 2], [0; 2]));
    }

    /// The end of a drag with the mouse, from `was` to `now` (visible frames). A moved tile trades places with the one under
    /// the pointer, a resized one takes the edges it touches with it.
    pub fn dropped(&mut self, win: Win, was: Rect, now: Rect, pointer: (i32, i32)) {
        let Some(name) = self.space_of(win).map(str::to_string) else { return };
        if self.floats(win) {
            if let Some(k) = self.wins.get_mut(&win) {
                k.rect = now;
            }
            return;
        }
        if (was.w, was.h) != (now.w, now.h) {
            for (dir, px) in now.grown_since(&was).into_iter().filter(|g| g.1 != 0) {
                self.resize_tile(win, dir, Amount::Pixels(px));
            }
            if let Some(k) = self.wins.get_mut(&win) {
                k.min = [k.min[0].min(now.w), k.min[1].min(now.h)]; // it has just been that small
            }
            return;
        }
        let Some(layout) = self.spaces.get(&name).map(|s| self.layout(s)) else { return };
        if let Some(&(other, _)) = layout.wins.iter().find(|(w, r)| *w != win && r.contains(pointer)) {
            if let Some(s) = self.spaces.get_mut(&name) {
                s.tree.swap(win, other);
            }
        } else if let Some(m) = self.monitors.iter().position(|m| m.full.contains(pointer)) {
            let to = self.monitors[m].shown.clone();
            self.send(win, &to);
        }
    }
}
