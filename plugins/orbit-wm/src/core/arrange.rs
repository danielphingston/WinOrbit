//! From the tree to rectangles.
use std::collections::HashMap;

use super::geom::{Axis, Rect};
use super::tree::{Id, Kind, Tabs, Tree, Win};

/// Where everything is, splits included.
#[derive(Debug, Default)]
pub struct Layout {
    nodes: HashMap<Id, Rect>,
    gap: i32,
    /// The height of a title in a strip of tabs.
    title: i32,
    pub wins: Vec<(Win, Rect)>,
    pub strips: Vec<Strip>,
    pub icons: Vec<Icons>,
}

/// A part of the tree there is no room for: a tile with the icons of its windows.
#[derive(Debug, Clone, PartialEq)]
pub struct Icons {
    pub id: Id,
    pub rect: Rect,
    /// Each one with the place of its icon.
    pub wins: Vec<(Win, Rect)>,
}

/// The titles above tabs, or above stacked windows.
#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    pub rect: Rect,
    pub tabs: Vec<Tab>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    /// The window to go to.
    pub win: Win,
    /// The windows behind it: more than one for a split.
    pub all: Vec<Win>,
    pub rect: Rect,
    /// It is the one that is seen.
    pub on: bool,
}

impl Layout {
    /// The least width and height of a tile with icons.
    fn small(&self) -> i32 {
        self.title * 5 / 2
    }

    pub(in crate::core) fn place(&self, id: Id) -> Option<Rect> {
        self.nodes.get(&id).copied()
    }

    /// The pixels that a split shares out between its `n` children.
    pub fn room(&self, split: Id, axis: Axis, n: usize) -> i32 {
        self.nodes.get(&split).map_or(0, |r| r.along(axis)) - self.gap * n.saturating_sub(1) as i32
    }
}

impl Tree {
    /// Fills `area` with what is zoomed into, with `gap` between neighbours and titles `title` high over tabs. `min` is the smallest size a window is known to take, zeros if unknown.
    pub fn arrange(&self, area: Rect, gap: i32, title: i32, min: &dyn Fn(Win) -> [i32; 2]) -> Layout {
        let mut out = Layout { gap, title, ..Layout::default() };
        let mut needs = HashMap::new();
        self.put(self.zoom, area, min, &mut needs, &mut out);
        out
    }

    fn put(&self, id: Id, r: Rect, min: &dyn Fn(Win) -> [i32; 2], needs: &mut HashMap<Id, [i32; 2]>, out: &mut Layout) {
        if id != self.zoom && !self.fits(id, r, out, min) {
            return self.collapse(id, r, out);
        }
        out.nodes.insert(id, r);
        let (axis, kids) = match self.nodes.get(&id).map(|n| &n.kind) {
            Some(Kind::Win(w)) => return out.wins.push((*w, r)),
            Some(Kind::Split { tabs: Some(t), kids, .. }) => {
                let Some(on) = self.current(id) else { return };
                let strip = self.strip(*t, kids, on, r, out.title);
                let below = strip.rect.h;
                out.strips.push(strip);
                return self.put(on, Rect::new(r.x, r.y + below, r.w, (r.h - below).max(1)), min, needs, out);
            }
            Some(Kind::Split { axis, kids, .. }) if !kids.is_empty() => (*axis, kids),
            _ => return,
        };
        let shares: Vec<f64> = kids.iter().map(|k| self.nodes[k].share).collect();
        let mut least: Vec<i32> = kids.iter().map(|&k| self.need(k, out, min, needs)[axis as usize]).collect();
        let room = r.along(axis) - out.gap * (kids.len() as i32 - 1);
        let mut icons = 0; // how many windows at the end have no room
        if least.iter().sum::<i32>() > room {
            least = kids.iter().map(|&k| self.compact(k, out, min)[axis as usize]).collect();
            let mut total: i32 = least.iter().sum();
            for i in (1..kids.len()).rev() {
                if id != self.zoom || total <= room {
                    break;
                }
                let next = least[i].min(out.small());
                total -= least[i] - next;
                least[i] = next;
                icons = kids.len() - i;
            }
        }
        let mut at = 0;
        for (i, (&k, len)) in kids.iter().zip(lengths(room, &shares, &least)).enumerate() {
            let part = match axis {
                Axis::Across => Rect::new(r.x + at, r.y, len, r.h),
                Axis::Down => Rect::new(r.x, r.y + at, r.w, len),
            };
            match self.nodes[&k].kind {
                Kind::Win(_) if i + icons >= kids.len() => self.collapse(k, part, out),
                // if not even the whole screen is enough for it, it is seen as far as that goes
                Kind::Win(w) => {
                    out.nodes.insert(k, part);
                    out.wins.push((w, part));
                }
                Kind::Split { .. } => self.put(k, part, min, needs, out),
            }
            at += len + out.gap;
        }
    }

    fn strip(&self, tabs: Tabs, kids: &[Id], on: Id, r: Rect, title: i32) -> Strip {
        let n = kids.len() as i32;
        let part = |i: i32| (r.w as i64 * i as i64 / n as i64) as i32;
        let place = |i: i32| match tabs {
            Tabs::Tabbed => Rect::new(r.x + part(i), r.y, part(i + 1) - part(i), title.min(r.h / 2)),
            Tabs::Stacked => {
                let high = title.min(r.h / 2 / n); // never more than half of the room
                Rect::new(r.x, r.y + high * i, r.w, high)
            }
        };
        let high = if tabs == Tabs::Stacked { place(0).h * n } else { place(0).h };
        let tab = |(i, &k): (usize, &Id)| {
            let (win, all) = self.behind(k);
            Some(Tab { win: win?, all, rect: place(i as i32), on: k == on })
        };
        Strip { rect: Rect::new(r.x, r.y, r.w, high), tabs: kids.iter().enumerate().filter_map(tab).collect() }
    }

    fn collapse(&self, id: Id, r: Rect, out: &mut Layout) {
        let wins = self.behind(id).1;
        let places = r.grid(wins.len() as i32, out.title * 2);
        out.icons.push(Icons { id, rect: r, wins: wins.into_iter().zip(places).collect() });
    }

    /// Whether `r` is enough for what is directly in `id`. Splits in it can be icons if need be.
    fn fits(&self, id: Id, r: Rect, of: &Layout, min: &dyn Fn(Win) -> [i32; 2]) -> bool {
        let least = match &self.nodes[&id].kind {
            Kind::Win(w) => min(*w),
            Kind::Split { tabs, axis, kids, .. } => self.around(*tabs, *axis, kids.iter().map(|&k| self.compact(k, of, min)), of),
        };
        least[0] <= r.w && least[1] <= r.h
    }

    /// As `need`, with splits as icons.
    fn compact(&self, id: Id, of: &Layout, min: &dyn Fn(Win) -> [i32; 2]) -> [i32; 2] {
        match self.nodes[&id].kind {
            Kind::Win(w) => min(w),
            Kind::Split { .. } => [of.small(); 2],
        }
    }

    /// The smallest width and height everything below `id` fits into (memoized so spiral trees stay O(N)).
    fn need(&self, id: Id, of: &Layout, min: &dyn Fn(Win) -> [i32; 2], memo: &mut HashMap<Id, [i32; 2]>) -> [i32; 2] {
        if let Some(&cached) = memo.get(&id) {
            return cached;
        }
        let got = match &self.nodes[&id].kind {
            Kind::Win(w) => min(*w),
            Kind::Split { tabs, axis, kids, .. } => {
                let vals: Vec<[i32; 2]> = kids.iter().map(|&k| self.need(k, of, min, memo)).collect();
                self.around(*tabs, *axis, vals.into_iter(), of)
            }
        };
        memo.insert(id, got);
        got
    }

    /// What a split needs, from what its children do.
    fn around(&self, tabs: Option<Tabs>, axis: Axis, kids: impl Iterator<Item = [i32; 2]>, of: &Layout) -> [i32; 2] {
        let kids: Vec<[i32; 2]> = kids.collect();
        let most = |i: usize| kids.iter().map(|k| k[i]).max().unwrap_or(0);
        if let Some(t) = tabs {
            // the tabs behind count too, or everything would move with each change of tabs
            return [most(0), most(1) + of.title * if t == Tabs::Stacked { kids.len() as i32 } else { 1 }];
        }
        let (along, across) = (axis as usize, axis.other() as usize);
        let mut sum = [0, 0];
        sum[along] = of.gap * kids.len().saturating_sub(1) as i32 + kids.iter().map(|k| k[along]).sum::<i32>();
        sum[across] = most(across);
        sum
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
        let l = t.arrange(Rect::new(10, 20, 1010, 500), 10, 0, &|_| [0, 0]);
        assert_eq!(l.wins, [(1, Rect::new(10, 20, 500, 500)), (2, Rect::new(520, 20, 500, 500))]);
        assert_eq!(l.room(ROOT, Axis::Across, 2), 1000);
    }

    #[test]
    fn a_window_that_needs_more_gets_it_from_the_others() {
        let mut t = Tree::default();
        (1..=2).for_each(|w| t.insert(w));
        t.split(Some(Axis::Down));
        t.insert(3);
        let l = t.arrange(Rect::new(0, 0, 1000, 800), 0, 0, &|w| if w == 3 { [600, 500] } else { [0, 0] });
        assert_eq!(l.wins[0].1.w, 400);
        assert_eq!((l.wins[1].1.h, l.wins[2].1.h), (300, 500));
    }
}
