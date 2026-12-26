//! From the tree to rectangles.
use std::collections::HashMap;

use super::geom::{Axis, Rect};
use super::tree::{Id, Kind, Tree, Win};

/// Where everything is, splits included.
#[derive(Debug, Default)]
pub struct Layout {
    nodes: HashMap<Id, Rect>,
    gap: i32,
    pub wins: Vec<(Win, Rect)>,
}

impl Layout {
    /// The pixels that a split shares out between its `n` children.
    pub fn room(&self, split: Id, axis: Axis, n: usize) -> i32 {
        self.nodes.get(&split).map_or(0, |r| r.along(axis)) - self.gap * n.saturating_sub(1) as i32
    }
}

impl Tree {
    /// Fills `area` with what is zoomed into, with `gap` between neighbours. `min` is the smallest size a window is known to take, zeros if unknown.
    pub fn arrange(&self, area: Rect, gap: i32, min: &dyn Fn(Win) -> [i32; 2]) -> Layout {
        let mut out = Layout { gap, ..Layout::default() };
        self.put(self.zoom, area, min, &mut out);
        out
    }

    fn put(&self, id: Id, r: Rect, min: &dyn Fn(Win) -> [i32; 2], out: &mut Layout) {
        out.nodes.insert(id, r);
        let (axis, kids) = match self.nodes.get(&id).map(|n| &n.kind) {
            Some(Kind::Win(w)) => return out.wins.push((*w, r)),
            Some(Kind::Split { axis, kids, .. }) if !kids.is_empty() => (*axis, kids),
            _ => return,
        };
        let shares: Vec<f64> = kids.iter().map(|k| self.nodes[k].share).collect();
        let least: Vec<i32> = kids.iter().map(|&k| self.need(k, out.gap, min)[axis as usize]).collect();
        let room = r.along(axis) - out.gap * (kids.len() as i32 - 1);
        let mut at = 0;
        for (&k, len) in kids.iter().zip(lengths(room, &shares, &least)) {
            let part = match axis {
                Axis::Across => Rect::new(r.x + at, r.y, len, r.h),
                Axis::Down => Rect::new(r.x, r.y + at, r.w, len),
            };
            self.put(k, part, min, out);
            at += len + out.gap;
        }
    }

    /// The smallest width and height everything below `id` fits into.
    fn need(&self, id: Id, gap: i32, min: &dyn Fn(Win) -> [i32; 2]) -> [i32; 2] {
        match self.nodes.get(&id).map(|n| &n.kind) {
            Some(Kind::Win(w)) => min(*w),
            Some(Kind::Split { axis, kids, .. }) => {
                let (along, across) = (*axis as usize, axis.other() as usize);
                let mut sum = [0, 0];
                sum[along] = gap * kids.len().saturating_sub(1) as i32;
                for &k in kids {
                    let n = self.need(k, gap, min);
                    sum[along] += n[along];
                    sum[across] = sum[across].max(n[across]);
                }
                sum
            }
            None => [0, 0],
        }
    }
}

/// Shares `room` out, giving each one at least its `least` if there is room for that at all. The result adds up exactly.
fn lengths(room: i32, shares: &[f64], least: &[i32]) -> Vec<i32> {
    let room = room.max(shares.len() as i32);
    let mut fixed = vec![false; shares.len()];
    let fits = least.iter().sum::<i32>() <= room;
    let mut out: Vec<i32>;
    loop {
        let taken: i32 = least.iter().zip(&fixed).filter(|f| *f.1).map(|f| f.0).sum();
        let of: f64 = shares.iter().zip(&fixed).filter(|f| !f.1).map(|f| f.0).sum();
        let part = |i: usize| ((room - taken) as f64 * shares[i] / of.max(1e-9)).floor() as i32;
        out = (0..shares.len()).map(|i| if fixed[i] { least[i] } else { part(i) }).collect();
        let short: Vec<usize> = (0..shares.len()).filter(|&i| fits && !fixed[i] && out[i] < least[i]).collect();
        if short.is_empty() {
            break;
        }
        short.into_iter().for_each(|i| fixed[i] = true);
    }
    // what rounding left over, a pixel each
    let mut left = room - out.iter().sum::<i32>();
    while left > 0 {
        for len in out.iter_mut().take(left as usize) {
            *len += 1;
            left -= 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::tree::ROOT;

    #[test]
    fn lengths_add_up_and_respect_minimums() {
        assert_eq!(lengths(1000, &[1.0 / 3.0; 3], &[0; 3]), [334, 333, 333]);
        assert_eq!(lengths(1000, &[0.5, 0.5], &[700, 0]), [700, 300]);
        assert_eq!(lengths(1000, &[0.6, 0.2, 0.2], &[0, 300, 300]), [400, 300, 300]);
        // no room for that: as if nobody had asked
        assert_eq!(lengths(1000, &[0.5, 0.5], &[700, 700]), [500, 500]);
    }

    #[test]
    fn the_gap_lies_between_neighbours_only() {
        let mut t = Tree::default();
        (1..=2).for_each(|w| t.insert(w));
        let l = t.arrange(Rect::new(10, 20, 1010, 500), 10, &|_| [0, 0]);
        assert_eq!(l.wins, [(1, Rect::new(10, 20, 500, 500)), (2, Rect::new(520, 20, 500, 500))]);
        assert_eq!(l.room(ROOT, Axis::Across, 2), 1000);
    }

    #[test]
    fn a_window_that_needs_more_gets_it_from_the_others() {
        let mut t = Tree::default();
        (1..=2).for_each(|w| t.insert(w));
        t.split(Some(Axis::Down));
        t.insert(3);
        let l = t.arrange(Rect::new(0, 0, 1000, 800), 0, &|w| if w == 3 { [600, 500] } else { [0, 0] });
        assert_eq!(l.wins[0].1.w, 400);
        assert_eq!((l.wins[1].1.h, l.wins[2].1.h), (300, 500));
    }
}
