//! Where the hub and the clusters go.
mod drag;
mod shelves;
mod upright;

use crate::config::{Side, View};
use crate::geom::*;
pub use drag::{place, Grip, Placed};
pub use shelves::{shelf_body, shelf_title, shelves, Cards, COVER};
pub use upright::arrange_upright;

pub const WORLD_H: f64 = 900.0;
/// Height of a cluster's title strip in world units.
pub const TITLE_H: f64 = 26.0;

pub struct Arrangement {
    pub hub: R,
    /// Same order as the blocks passed to [`arrange`].
    pub clusters: Vec<R>,
    pub world: R,
}

/// Where a block belongs. Every view has a place for each seat, and most take several blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seat {
    /// The middle of the map. For one block only.
    Middle,
    /// Small, beside the hub. For one block each.
    LeftCorner,
    RightCorner,
    /// Above the others on the left.
    LeftTop,
    Left,
    Right,
    /// At the outer edge of home.
    Dock(Side),
    /// Off-screen wing space outside home (left or right of home's bounds).
    Wing(Side),
}

/// What a block asks for.
#[derive(Debug, Clone, Copy)]
pub struct Ask {
    pub seat: Seat,
    /// Its share of the space next to others.
    pub weight: f64,
}

/// Places the hub and every cluster for a view. Views differ only in these rects, which is
/// what lets one morph into another.
pub fn arrange(view: View, aspect: f64, asks: &[Ask]) -> Arrangement {
    let aspect = aspect.clamp(0.5, 3.8);
    let view = if aspect < 1.2 && view == View::Stellar { View::Matrix } else { view };
    let world = R::centered(v2(0.0, 0.0), WORLD_H * aspect, WORLD_H);
    let area = usable(world);
    let (hub, mut clusters) = match view {
        View::Stellar => stellar(area, asks),
        View::Matrix => matrix(area, asks),
        View::Spectra => spectra(area, asks),
    };
    place_wings(world, asks, &mut clusters);
    Arrangement { hub, clusters, world }
}

/// Arranges `Seat::Wing(Side)` blocks in the off-screen Left/Right spaces outside `world`.
fn place_wings(world: R, asks: &[Ask], out: &mut [R]) {
    for side in [Side::Left, Side::Right] {
        let items: Vec<usize> = asks.iter().enumerate().filter_map(|(i, a)| (a.seat == Seat::Wing(side)).then_some(i)).collect();
        if items.is_empty() { continue; }
        let ox = if side == Side::Left { world.x - world.w } else { world.right() };
        let wing = usable(R::new(ox, world.y, world.w, world.h));
        let (cols, rows) = (if items.len() == 1 { 1 } else { 2 }, items.len().div_ceil(if items.len() == 1 { 1 } else { 2 }));
        let box_r = R::centered(wing.center(), if items.len() == 1 { (wing.w * 0.56).min(640.0) } else { wing.w }.min(wing.w), wing.h);
        let (cw, ch) = ((box_r.w - GAP * (cols - 1) as f64) / cols as f64, (box_r.h - GAP * (rows - 1) as f64) / rows as f64);
        for (k, &i) in items.iter().enumerate() {
            out[i] = R::new(box_r.x + (k % cols) as f64 * (cw + GAP), box_r.y + (k / cols) as f64 * (ch + GAP), cw, ch);
        }
    }
}

const GAP: f64 = 20.0;

/// The part of the world that blocks may cover. The bottom margin leaves room for the HUD strip.
fn usable(world: R) -> R {
    R::new(world.x + 28.0, world.y + 26.0, world.w - 56.0, world.h - 74.0)
}

fn stack(area: R, items: &[(usize, f64)], out: &mut [R]) {
    let total: f64 = items.iter().map(|i| i.1).sum();
    let free = area.h - GAP * (items.len().max(1) - 1) as f64;
    let mut y = area.y;
    for &(i, w) in items {
        let h = free * w / total;
        out[i] = R::new(area.x, y, area.w, h);
        y += h + GAP;
    }
}

/// Splits items, in order, into `rows` rows. Heights and widths follow the weights, so every
/// item gets an area in proportion to its weight.
fn flow(weights: &[f64], area: R, gap: f64, rows: usize) -> Vec<R> {
    let total: f64 = weights.iter().sum();
    let rows = rows.clamp(1, weights.len().max(1));
    let mut lines: Vec<Vec<usize>> = vec![vec![]; rows];
    let mut before = 0.0;
    for (i, w) in weights.iter().enumerate() {
        let row = ((before + w / 2.0) / total * rows as f64) as usize;
        lines[row.min(rows - 1)].push(i);
        before += w;
    }
    lines.retain(|l| !l.is_empty());
    let free = area.h - gap * (lines.len().max(1) - 1) as f64;
    let mut out = vec![R::default(); weights.len()];
    let mut y = area.y;
    for l in lines {
        let sum: f64 = l.iter().map(|i| weights[*i]).sum();
        let h = free * sum / total;
        let room = area.w - gap * (l.len() - 1) as f64;
        let mut x = area.x;
        for i in l {
            let w = room * weights[i] / sum;
            out[i] = R::new(x, y, w, h);
            x += w + gap;
        }
        y += h + gap;
    }
    out
}

/// A large hub over the windows, with places and recent files in its upper corners. Installed
/// apps head the left column, docked ones are at the foot of either.
fn stellar(a: R, asks: &[Ask]) -> (R, Vec<R>) {
    let mut out = vec![R::default(); asks.len()];
    let mid = (a.w * 0.46).clamp(420.0, 860.0);
    let side = (a.w - mid - 2.0 * GAP) / 2.0;
    let left = R::new(a.x, a.y, side, a.h);
    let centre = R::new(left.right() + GAP, a.y, mid, a.h);
    let right = R::new(centre.right() + GAP, a.y, side, a.h);
    let d = (a.h * 0.57).min(mid * 0.66);
    let hub = R::new(centre.center().x - d / 2.0, a.y, d, d);
    // The clock is round, so its corners leave these more room than the gap says.
    let wing = (mid - d) / 2.0 - GAP / 2.0;
    let (mut l, mut r) = (vec![], vec![]);
    for (i, &Ask { seat, weight }) in asks.iter().enumerate() {
        match seat {
            Seat::Middle => out[i] = R::new(centre.x, hub.bottom() + GAP, mid, a.bottom() - hub.bottom() - GAP),
            Seat::LeftCorner => out[i] = R::new(centre.x, a.y, wing, a.h * 0.12),
            Seat::RightCorner => out[i] = R::new(centre.right() - wing, a.y, wing, a.h * 0.165),
            Seat::Right | Seat::Dock(Side::Right) => r.push((i, weight)),
            Seat::LeftTop | Seat::Left | Seat::Dock(Side::Left) => l.push((i, weight)),
            Seat::Wing(_) => {}
        }
    }
    let rank = |&(i, _): &(usize, f64)| match asks[i].seat {
        Seat::LeftTop => 0,
        Seat::Dock(_) => 2,
        _ => 1,
    };
    l.sort_by_key(rank);
    r.sort_by_key(rank);
    stack(left, &l, &mut out);
    stack(right, &r, &mut out);
    (hub, out)
}

fn matrix(a: R, asks: &[Ask]) -> (R, Vec<R>) {
    let on_home = asks.iter().filter(|a| !matches!(a.seat, Seat::Wing(_))).count();
    let cells = grid(on_home + 1, a, a.w / a.h, GAP, f64::MAX);
    // `grid` keeps an aspect; stretch the cells so the whole area is used.
    let cols = cells.iter().filter(|c| c.y == cells[0].y).count().max(1);
    let rows = cells.len().div_ceil(cols);
    let (w, h) = (
        (a.w - GAP * (cols - 1) as f64) / cols as f64,
        (a.h - GAP * (rows - 1) as f64) / rows as f64,
    );
    let cell = |i: usize| R::new(a.x + (i % cols) as f64 * (w + GAP), a.y + (i / cols) as f64 * (h + GAP), w, h);
    let mut free: Vec<R> = (0..cells.len()).map(cell).collect();
    let mut nearest = |to: V2| {
        let i = (0..free.len()).min_by(|x, y| free[*x].center().dist(to).total_cmp(&free[*y].center().dist(to)));
        free.remove(i.expect("one cell per cluster"))
    };
    let mut out = vec![R::default(); asks.len()];
    let c = a.center();
    // The ones with a fixed place choose first, the rest fill up from the top left.
    for (i, ask) in asks.iter().enumerate() {
        match ask.seat {
            Seat::Middle => out[i] = nearest(c),
            Seat::RightCorner => out[i] = nearest(v2(c.x, c.y + h)),
            Seat::Dock(Side::Left) => out[i] = nearest(v2(a.x, c.y)),
            Seat::Dock(Side::Right) => out[i] = nearest(v2(a.right(), c.y)),
            _ => {}
        }
    }
    let hub = nearest(v2(c.x, a.y)).fit(1.0);
    for (i, r) in out.iter_mut().enumerate() {
        if r.w == 0.0 && !matches!(asks[i].seat, Seat::Wing(_)) {
            *r = free.remove(0);
        }
    }
    (hub, out)
}

fn spectra(a: R, asks: &[Ask]) -> (R, Vec<R>) {
    let mut out = vec![R::default(); asks.len()];
    let top = a.h * 0.42;
    let dock_w = a.w * 0.15;
    let edge = |side| if asks.iter().any(|a| a.seat == Seat::Dock(side)) { dock_w + GAP } else { 0.0 };
    let x0 = a.x + edge(Side::Left);
    let x1 = a.right() - edge(Side::Right);
    let wing = top.min((x1 - x0) * 0.22);
    let hub = R::centered(v2(x0 + wing / 2.0, a.y + top / 2.0), wing, wing);
    let (mut bands, mut l, mut r) = (vec![], vec![], vec![]);
    for (i, &Ask { seat, weight }) in asks.iter().enumerate() {
        match seat {
            Seat::Middle => out[i] = R::new(x0 + wing + GAP, a.y, x1 - x0 - 2.0 * (wing + GAP), top),
            Seat::RightCorner => out[i] = R::new(x1 - wing, a.y, wing, top),
            Seat::Dock(Side::Left) => l.push((i, weight)),
            Seat::Dock(Side::Right) => r.push((i, weight)),
            Seat::Wing(_) => {}
            _ => bands.push(i),
        }
    }
    stack(R::new(a.x, a.y, dock_w, top), &l, &mut out);
    stack(R::new(a.right() - dock_w, a.y, dock_w, top), &r, &mut out);
    let weights: Vec<f64> = bands.iter().map(|i| asks[*i].weight).collect();
    let rows = if bands.len() > 3 { 2 } else { 1 };
    let rest = flow(&weights, R::new(a.x, a.y + top + GAP, a.w, a.h - top - GAP), GAP, rows);
    for (i, r) in bands.into_iter().zip(rest) {
        out[i] = r;
    }
    (hub, out)
}

/// `n` cells of the given aspect, as large as possible inside `area`, row-major from the top left.
pub fn grid(n: usize, area: R, aspect: f64, gap: f64, max_w: f64) -> Vec<R> {
    if n == 0 || area.w <= 0.0 || area.h <= 0.0 {
        return vec![R::default(); n];
    }
    let (mut best, mut cols) = (0.0, 1);
    for c in 1..=n {
        let r = n.div_ceil(c);
        let w = ((area.w - gap * (c - 1) as f64) / c as f64)
            .min((area.h - gap * (r - 1) as f64) / r as f64 * aspect);
        if w > best {
            (best, cols) = (w, c);
        }
    }
    let w = best.min(max_w).max(1e-9);
    let h = w / aspect;
    // Distribute left-over width between columns so rows span the plate.
    let gx = if cols > 1 && n > cols {
        ((area.w - w * cols as f64) / (cols - 1) as f64).clamp(gap, gap * 3.0)
    } else {
        gap
    };
    (0..n)
        .map(|i| R::new(area.x + (i % cols) as f64 * (w + gx), area.y + (i / cols) as f64 * (h + gap), w, h))
        .collect()
}

/// Like [`grid`], but cells grow up to `stretch` times wider to use left-over width.
pub fn wide_grid(n: usize, area: R, aspect: f64, gap: f64, max_w: f64, stretch: f64) -> Vec<R> {
    let mut cells = grid(n, area, aspect, gap, max_w);
    let cols = cells.iter().take_while(|c| c.y == cells[0].y).count().max(1);
    let Some(w0) = cells.first().map(|c| c.w) else { return cells };
    let w = ((area.w - gap * (cols - 1) as f64) / cols as f64).min(w0 * stretch).max(w0);
    let gx = if n > cols { ((area.w - w * cols as f64) / (cols.max(2) - 1) as f64).clamp(gap, gap * 3.0) } else { gap };
    for (i, c) in cells.iter_mut().enumerate() {
        c.w = w;
        c.x = area.x + (i % cols) as f64 * (w + gx);
    }
    cells
}

/// A row of large cells for the first items and a dense grid for the rest.
pub fn tiered(n: usize, area: R, gap: f64) -> Vec<R> {
    let k = (area.w / 62.0).floor().max(3.0) as usize;
    if n <= k * 2 {
        return grid(n, area, 0.95, gap, 90.0);
    }
    let w = (area.w - gap * (k - 1) as f64) / k as f64;
    let h = (w / 0.95).min(area.h * 0.45);
    let mut out: Vec<R> = (0..k).map(|i| R::new(area.x + i as f64 * (w + gap), area.y, w, h)).collect();
    let rest = R::new(area.x, area.y + h + gap, area.w, area.h - h - gap);
    out.extend(grid(n - k, rest, 1.0, gap * 0.6, w * 0.7));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ask(seat: Seat, weight: f64) -> Ask {
        Ask { seat, weight }
    }

    const ASKS: [Ask; 11] = [
        ask(Seat::Middle, 0.95),
        ask(Seat::Dock(Side::Left), 1.0),
        ask(Seat::Dock(Side::Right), 1.0),
        ask(Seat::Dock(Side::Right), 1.0),
        ask(Seat::LeftCorner, 0.95),
        ask(Seat::Left, 0.8),
        ask(Seat::LeftTop, 1.1),
        ask(Seat::Right, 1.9),
        ask(Seat::Right, 0.75),
        ask(Seat::RightCorner, 0.95),
        ask(Seat::Left, 0.8),
    ];

    #[test]
    fn clusters_never_overlap_in_any_view() {
        for view in View::ALL {
            for (aspect, n) in [0.6, 1.33, 1.6, 1.78, 2.39, 3.56].into_iter().flat_map(|a| [(a, 11), (a, 7), (a, 1)]) {
                let a = arrange(view, aspect, &ASKS[..n]);
                let mut all = a.clusters.clone();
                all.push(a.hub);
                for (i, x) in all.iter().enumerate() {
                    assert!(x.w > 50.0 && x.h > 50.0, "{view:?} {aspect} {i} {x:?}");
                    assert!(a.world.scaled(1.001).contains(v2(x.x, x.y)));
                    assert!(x.right() <= a.world.right() && x.bottom() <= a.world.bottom());
                    for y in &all[i + 1..] {
                        assert!(!x.inset(0.01).intersects(&y.inset(0.01)), "{view:?} {aspect} {x:?} {y:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn any_blocks_can_be_missing() {
        for view in View::ALL {
            for set in 0..1u32 << (ASKS.len() - 1) {
                let some: Vec<Ask> = (0..ASKS.len()).filter(|i| *i == 0 || set >> (i - 1) & 1 == 1).map(|i| ASKS[i]).collect();
                let a = arrange(view, 1.78, &some);
                for (i, x) in a.clusters.iter().enumerate() {
                    assert!(x.w > 50.0 && x.h > 50.0 && !x.inset(0.01).intersects(&a.hub.inset(0.01)), "{view:?} {set:b} {x:?}");
                    assert!(a.clusters[i + 1..].iter().all(|y| !x.inset(0.01).intersects(&y.inset(0.01))), "{view:?} {set:b}");
                }
            }
        }
    }

    #[test]
    fn windows_are_in_the_middle() {
        for view in View::ALL {
            for asks in [&ASKS[..], &ASKS[4..]].map(|x| [&[ASKS[0]], x].concat()) {
                let a = arrange(view, 1.78, &asks);
                let off = (a.clusters[0].center().x - a.world.center().x).abs();
                assert!(off < a.world.w * 0.17, "{view:?} {off}");
            }
        }
        let off = arrange(View::Stellar, 1.78, &ASKS).clusters[0].center().x.abs();
        assert!(off < 1.0, "{off}");
    }

    #[test]
    fn shelves_fill_the_area_without_overlap() {
        let area = R::new(5.0, 5.0, 430.0, 380.0);
        let counts = [&[3][..], &[5, 23, 32, 2, 4, 2, 60], &[1; 14]];
        for (counts, cards) in counts.into_iter().flat_map(|c| [(c, Cards::Covers), (c, Cards::Screens(1.78))]) {
            let s = shelves(counts, area, 8.0, cards);
            assert_eq!(s.len(), counts.len());
            for (i, x) in s.iter().enumerate() {
                assert!(x.w > 10.0 && x.h > 10.0 && x.right() <= area.right() + 0.01 && x.bottom() <= area.bottom() + 0.01);
                assert!(shelf_body(*x).h > 0.0);
                assert!(s[i + 1..].iter().all(|y| !x.inset(0.01).intersects(&y.inset(0.01))));
            }
        }
    }

    #[test]
    fn grids_stay_inside_their_area() {
        let area = R::new(10.0, 10.0, 555.0, 240.0);
        for n in [1, 2, 7, 12, 40, 151] {
            for cells in [grid(n, area, 1.5, 6.0, 1e9), grid(n, area, 0.66, 6.0, 1e9), wide_grid(n, area, 1.5, 6.0, 1e9, 1.4), tiered(n, area, 6.0)] {
                assert_eq!(cells.len(), n);
                for c in cells {
                    assert!(c.right() <= area.right() + 0.01 && c.bottom() <= area.bottom() + 0.01, "{n} {c:?}");
                }
            }
        }
    }
}
