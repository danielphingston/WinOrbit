//! Moving and resizing a block by hand, with snapping.

use super::{usable, GAP};
use crate::geom::*;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
