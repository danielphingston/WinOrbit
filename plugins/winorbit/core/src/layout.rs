use crate::config::View;
use crate::geom::*;

pub const WORLD_H: f64 = 900.0;
/// Height of a cluster's title strip in world units.
pub const TITLE_H: f64 = 26.0;

pub struct Arrangement {
    pub hub: R,
    /// Same order as the `ids` passed to [`arrange`].
    pub clusters: Vec<R>,
    pub world: R,
}

/// Places the hub and every cluster for a view. Views differ only in these rects, which is
/// what lets one morph into another.
pub fn arrange(view: View, aspect: f64, ids: &[(&str, usize)]) -> Arrangement {
    let aspect = aspect.clamp(0.5, 3.8);
    let view = if aspect < 1.2 && view == View::Stellar { View::Matrix } else { view };
    let world = R::centered(v2(0.0, 0.0), WORLD_H * aspect, WORLD_H);
    let area = usable(world);
    let (hub, clusters) = match view {
        View::Stellar => stellar(area, ids),
        View::Matrix => matrix(area, ids),
        View::Spectra => spectra(area, ids),
    };
    Arrangement { hub, clusters, world }
}

const GAP: f64 = 20.0;

/// The part of the world that blocks may cover. The bottom margin leaves room for the HUD strip.
fn usable(world: R) -> R {
    R::new(world.x + 28.0, world.y + 26.0, world.w - 56.0, world.h - 74.0)
}

const MIN_BLOCK: (f64, f64) = (130.0, 100.0);
const GRID: f64 = 20.0;

/// Where a dragged block ends up, and the lines it snapped to (x and y).
pub type Placed = (R, [Option<f64>; 2]);

/// What the user is doing to a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    Move,
    /// Dragging an edge or corner: -1 is left or top, 1 right or bottom, 0 leaves the axis alone.
    Edge(i8, i8),
}

/// Keeps a moved or resized block on the map. Within `reach` of another block's edge, or the
/// usual gap away from it, it snaps there; elsewhere to a grid. `None` never snaps.
pub fn place(r: R, grip: Grip, others: &[R], world: R, reach: Option<f64>) -> Placed {
    let area = usable(world);
    let (ex, ey) = match grip {
        Grip::Move => (Some(0), Some(0)),
        Grip::Edge(x, y) => ((x != 0).then_some(x), (y != 0).then_some(y)),
    };
    let x = ex.map(|e| axis((r.x, r.w), e, others.iter().map(|o| (o.x, o.w)), (area.x, area.w), MIN_BLOCK.0, reach));
    let y = ey.map(|e| axis((r.y, r.h), e, others.iter().map(|o| (o.y, o.h)), (area.y, area.h), MIN_BLOCK.1, reach));
    let (x, y) = (x.unwrap_or((r.x, r.w, None)), y.unwrap_or((r.y, r.h, None)));
    (R::new(x.0, y.0, x.1, y.1), [x.2, y.2])
}

/// One dimension of [`place`]: position and length. `edge` is 0 when the whole block moves.
fn axis(
    (at, len): (f64, f64),
    edge: i8,
    others: impl Iterator<Item = (f64, f64)>,
    (start, room): (f64, f64),
    min: f64,
    reach: Option<f64>,
) -> (f64, f64, Option<f64>) {
    let end = start + room;
    // Lines for the near and the far edge of the block.
    let (mut near, mut far) = (vec![start], vec![end]);
    for (o, l) in others {
        near.extend([o, o + l + GAP]);
        far.extend([o + l, o - GAP]);
    }
    let closest = |lines: &[f64], v: f64| lines.iter().map(|l| (l - v, v)).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
    let mut by = 0.0;
    let mut line = None;
    if let Some(reach) = reach {
        let moving = if edge > 0 { at + len } else { at };
        by = ((moving - start) / GRID).round() * GRID + start - moving;
        let options = [closest(&near, at).filter(|_| edge <= 0), closest(&far, at + len).filter(|_| edge >= 0)];
        let best = options.into_iter().flatten().min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
        if let Some((d, edge)) = best.filter(|b| b.0.abs() <= reach) {
            (by, line) = (d, Some(edge + d));
        }
    }
    let same = |a: f64, b: f64| (a - b).abs() < 0.01;
    match edge {
        0 => {
            let len = len.min(room);
            let to = (at + by).clamp(start, end - len);
            (to, len, line.filter(|_| same(to, at + by)))
        }
        1.. => {
            let to = (at + len + by).min(end).max(at + min);
            (at, to - at, line.filter(|l| same(*l, to)))
        }
        _ => {
            let to = (at + by).min(at + len - min).max(start);
            (to, at + len - to, line.filter(|l| same(*l, to)))
        }
    }
}

/// Share of a column a cluster asks for.
fn weight((id, n): (&str, usize)) -> f64 {
    match id {
        "apps" => 1.1,
        "games" => 1.9,
        "settings" => 0.75,
        _ if id.starts_with("dock:") => 1.0,
        _ if n > 6 => 0.95,
        _ => 0.8,
    }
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

/// Panels for groups of covers. Picks the number of rows that shows the smallest cover largest.
pub fn shelves(counts: &[usize], area: R, gap: f64) -> Vec<R> {
    if counts.is_empty() || area.w <= 0.0 || area.h <= 0.0 {
        return vec![R::default(); counts.len()];
    }
    let weights: Vec<f64> = counts.iter().map(|&n| (n as f64).clamp(9.0, 60.0)).collect();
    let smallest = |rs: &[R]| {
        let cover = |(r, n): (&R, &usize)| grid(*n, shelf_body(*r), COVER, gap * 0.5, f64::MAX).first().map_or(0.0, |c| c.w);
        rs.iter().zip(counts).map(cover).fold(f64::MAX, f64::min)
    };
    (1..=counts.len())
        .map(|rows| flow(&weights, area, gap, rows))
        .max_by(|a, b| smallest(a).total_cmp(&smallest(b)))
        .unwrap_or_default()
}

/// Width by height of a game cover.
pub const COVER: f64 = 2.0 / 3.0;

/// Height of a shelf's title. The same on every shelf, so small ones stay readable.
/// `unit` is the length of one world unit in the space `r` is in.
pub fn shelf_title(r: R, unit: f64) -> f64 {
    (18.0 * unit).min(r.h * 0.26).min(r.w * 0.24)
}

pub fn shelf_body(r: R) -> R {
    let (t, m) = (shelf_title(r, 1.0), r.w.min(r.h) * 0.035);
    R::new(r.x + m, r.y + t, r.w - 2.0 * m, r.h - t - m)
}

/// Windows sit in the middle of the screen with the hub above them, between places and recent
/// files. Docked apps head the outer columns.
fn stellar(a: R, ids: &[(&str, usize)]) -> (R, Vec<R>) {
    let mut out = vec![R::default(); ids.len()];
    let mid = (a.w * 0.46).clamp(420.0, 860.0);
    let side = (a.w - mid - 2.0 * GAP) / 2.0;
    let left = R::new(a.x, a.y, side, a.h);
    let centre = R::new(left.right() + GAP, a.y, mid, a.h);
    let right = R::new(centre.right() + GAP, a.y, side, a.h);
    let d = (a.h * 0.31).min(mid * 0.4);
    let hub = R::new(centre.center().x - d / 2.0, a.y, d, d);
    let wing = (mid - d) / 2.0 - GAP;
    let (mut l, mut r) = (vec![], vec![]);
    for (i, id) in ids.iter().enumerate() {
        let w = weight(*id);
        match id.0 {
            "windows" => out[i] = R::new(centre.x, hub.bottom() + GAP, mid, a.bottom() - hub.bottom() - GAP),
            "places" => out[i] = R::new(centre.x, a.y, wing, d),
            "recent" => out[i] = R::new(centre.right() - wing, a.y, wing, d),
            "games" | "settings" => r.push((i, w)),
            id if id.starts_with("dock:right") => r.push((i, w)),
            _ => l.push((i, w)),
        }
    }
    stack(left, &l, &mut out);
    stack(right, &r, &mut out);
    (hub, out)
}

fn matrix(a: R, ids: &[(&str, usize)]) -> (R, Vec<R>) {
    let cells = grid(ids.len() + 1, a, a.w / a.h, GAP, f64::MAX);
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
    let mut out = vec![R::default(); ids.len()];
    let c = a.center();
    // The ones with a fixed place choose first, the rest fill up from the top left.
    for (i, (id, _)) in ids.iter().enumerate() {
        match *id {
            "windows" => out[i] = nearest(c),
            "recent" => out[i] = nearest(v2(c.x, c.y + h)),
            _ if id.starts_with("dock:left") => out[i] = nearest(v2(a.x, c.y)),
            _ if id.starts_with("dock:right") => out[i] = nearest(v2(a.right(), c.y)),
            _ => {}
        }
    }
    let hub = nearest(v2(c.x, a.y)).fit(1.0);
    for r in out.iter_mut().filter(|r| r.w == 0.0) {
        *r = free.remove(0);
    }
    (hub, out)
}

fn spectra(a: R, ids: &[(&str, usize)]) -> (R, Vec<R>) {
    let mut out = vec![R::default(); ids.len()];
    let top = a.h * 0.42;
    let dock_w = a.w * 0.15;
    let docks = |side: &str| ids.iter().filter(|i| i.0.starts_with(side)).count() as f64;
    let (nl, nr) = (docks("dock:left"), docks("dock:right"));
    let x0 = a.x + nl.min(1.0) * (dock_w + GAP);
    let x1 = a.right() - nr.min(1.0) * (dock_w + GAP);
    let wing = top.min((x1 - x0) * 0.22);
    let hub = R::centered(v2(x0 + wing / 2.0, a.y + top / 2.0), wing, wing);
    let (mut bands, mut l, mut r) = (vec![], vec![], vec![]);
    for (i, id) in ids.iter().enumerate() {
        match id.0 {
            "windows" => out[i] = R::new(x0 + wing + GAP, a.y, x1 - x0 - 2.0 * (wing + GAP), top),
            "recent" => out[i] = R::new(x1 - wing, a.y, wing, top),
            id if id.starts_with("dock:left") => l.push((i, 1.0)),
            id if id.starts_with("dock:right") => r.push((i, 1.0)),
            _ => bands.push(i),
        }
    }
    stack(R::new(a.x, a.y, dock_w, top), &l, &mut out);
    stack(R::new(a.right() - dock_w, a.y, dock_w, top), &r, &mut out);
    let weights: Vec<f64> = bands.iter().map(|i| weight(ids[*i])).collect();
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

    const IDS: [(&str, usize); 11] = [
        ("windows", 9),
        ("dock:left:zen", 1),
        ("dock:right:chat", 1),
        ("dock:right:music", 1),
        ("places", 12),
        ("pinned", 5),
        ("apps", 150),
        ("games", 130),
        ("settings", 20),
        ("recent", 12),
        ("group:dev", 3),
    ];

    #[test]
    fn clusters_never_overlap_in_any_view() {
        for view in View::ALL {
            for (aspect, n) in [0.6, 1.33, 1.6, 1.78, 2.39, 3.56].into_iter().flat_map(|a| [(a, 11), (a, 7), (a, 1)]) {
                let a = arrange(view, aspect, &IDS[..n]);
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
    fn windows_are_in_the_middle() {
        for view in View::ALL {
            for ids in [&IDS[..], &IDS[4..]].map(|x| [&[IDS[0]], x].concat()) {
                let a = arrange(view, 1.78, &ids);
                let off = (a.clusters[0].center().x - a.world.center().x).abs();
                assert!(off < a.world.w * 0.17, "{view:?} {off}");
            }
        }
        let off = arrange(View::Stellar, 1.78, &IDS).clusters[0].center().x.abs();
        assert!(off < 1.0, "{off}");
    }

    #[test]
    fn blocks_snap_to_neighbours_then_the_grid() {
        let world = R::centered(v2(0.0, 0.0), 1600.0, 900.0);
        let area = usable(world);
        let other = R::new(0.0, 0.0, 300.0, 200.0);
        let r = R::new(324.0, 6.0, 200.0, 150.0);
        let (free, lines) = place(r, Grip::Move, &[other], world, None);
        assert_eq!((free, lines), (r, [None, None]));
        // A gap to the right of the other block, top edges level.
        let (p, lines) = place(r, Grip::Move, &[other], world, Some(8.0));
        assert_eq!((p.x, p.y, p.w, p.h), (320.0, 0.0, 200.0, 150.0));
        assert_eq!(lines, [Some(320.0), Some(0.0)]);
        let (p, lines) = place(R::new(-507.0, -300.0, 200.0, 150.0), Grip::Move, &[], world, Some(3.0));
        assert!(((p.x - area.x) / GRID).fract().abs() < 1e-9 && lines == [None, None]);
        // Resizing keeps the corner and respects the limits.
        let (p, _) = place(R::new(320.0, 0.0, 9.0, 9000.0), Grip::Edge(1, 1), &[other], world, None);
        assert_eq!((p.x, p.y, p.w), (320.0, 0.0, MIN_BLOCK.0));
        assert!((p.bottom() - area.bottom()).abs() < 1e-9);
        // The left edge moves alone and snaps a gap away from the neighbour.
        let (p, lines) = place(R::new(326.0, 7.0, 294.0, 150.0), Grip::Edge(-1, 0), &[other], world, Some(8.0));
        assert_eq!((p, lines), (R::new(320.0, 7.0, 300.0, 150.0), [Some(320.0), None]));
        // Never off the map.
        let (p, _) = place(R::new(5000.0, -5000.0, 200.0, 150.0), Grip::Move, &[other], world, Some(8.0));
        assert!((p.right() - area.right()).abs() < 1e-9 && p.y == area.y);
    }

    #[test]
    fn shelves_fill_the_area_without_overlap() {
        let area = R::new(5.0, 5.0, 430.0, 380.0);
        for counts in [&[3][..], &[5, 23, 32, 2, 4, 2, 60], &[1; 14]] {
            let s = shelves(counts, area, 8.0);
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
