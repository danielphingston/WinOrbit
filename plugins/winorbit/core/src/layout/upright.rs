//! The layout for a tablet held upright: the clock and the windows on top, the rest in two columns.
use super::{place_wings, stack, usable, Arrangement, Ask, Seat, GAP, WORLD_H};
use crate::geom::*;

/// Like [`super::arrange`]. All views look the same here: there is only one way that fits.
pub fn arrange_upright(aspect: f64, asks: &[Ask]) -> Arrangement {
    let world = R::centered(v2(0.0, 0.0), WORLD_H * aspect.clamp(0.5, 1.0), WORLD_H);
    let a = usable(world);
    let mut out = vec![R::default(); asks.len()];
    let of = |f: &dyn Fn(Seat) -> bool| (0..asks.len()).filter(|&i| f(asks[i].seat)).map(|i| (i, asks[i].weight)).collect::<Vec<_>>();
    let corner = |s| matches!(s, Seat::LeftCorner | Seat::RightCorner);
    let (middle, corners) = (of(&|s| s == Seat::Middle), of(&corner));
    let rest = of(&|s| s != Seat::Middle && !corner(s) && !matches!(s, Seat::Wing(_)));

    let d = (a.h * 0.24).min(a.w * 0.48);
    let beside = R::new(a.x + d + GAP, a.y, a.w - d - GAP, d);
    let hub = if corners.is_empty() { R::centered(v2(a.center().x, a.y + d / 2.0), d, d) } else { R::new(a.x, a.y, d, d) };
    stack(beside, &corners, &mut out);

    let mut y = a.y + d + GAP;
    if !middle.is_empty() {
        let left = a.bottom() - y;
        let h = if rest.is_empty() { left } else { left * 0.36 };
        stack(R::new(a.x, y, a.w, h), &middle, &mut out);
        y += h + GAP;
    }
    // Each goes into the column that is shorter so far.
    let (mut l, mut r) = (vec![], vec![]);
    let sum = |v: &[(usize, f64)]| v.iter().map(|i| i.1).sum::<f64>();
    for i in rest {
        if sum(&l) <= sum(&r) { l.push(i) } else { r.push(i) }
    }
    let area = R::new(a.x, y, a.w, a.bottom() - y);
    let w = if r.is_empty() { a.w } else { (a.w - GAP) / 2.0 };
    stack(R { w, ..area }, &l, &mut out);
    stack(R { x: area.right() - w, w, ..area }, &r, &mut out);
    place_wings(world, asks, &mut out);
    Arrangement { hub, clusters: out, world }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Side;

    #[test]
    fn any_set_of_blocks_fits_without_overlap() {
        let seats = [Seat::Middle, Seat::Left, Seat::Left, Seat::LeftTop, Seat::Right, Seat::Right, Seat::LeftCorner, Seat::RightCorner, Seat::Dock(Side::Left), Seat::Dock(Side::Right)];
        let weights = [0.95, 0.8, 0.8, 1.1, 1.9, 0.75, 0.95, 0.95, 1.0, 1.0];
        for aspect in [0.5, 0.667, 0.75] {
            for set in 0..1u32 << seats.len() {
                let asks: Vec<Ask> = (0..seats.len()).filter(|i| set >> i & 1 == 1).map(|i| Ask { seat: seats[i], weight: weights[i] }).collect();
                let plan = arrange_upright(aspect, &asks);
                let all: Vec<R> = plan.clusters.iter().copied().chain([plan.hub]).collect();
                for (i, x) in all.iter().enumerate() {
                    assert!(x.w > 50.0 && x.h > 50.0, "{aspect} {set:b} {i} {x:?}");
                    assert!(x.x >= plan.world.x && x.right() <= plan.world.right() && x.y >= plan.world.y && x.bottom() <= plan.world.bottom());
                    assert!(all[i + 1..].iter().all(|y| !x.inset(0.01).intersects(&y.inset(0.01))), "{aspect} {set:b} {x:?}");
                }
            }
        }
    }

    #[test]
    fn widgets_stay_beside_home() {
        let asks = [Seat::Middle, Seat::Wing(Side::Left), Seat::Left].map(|seat| Ask { seat, weight: 1.0 });
        let plan = arrange_upright(0.667, &asks);
        assert!(plan.clusters[1].right() <= plan.world.x && plan.clusters[1].w > 50.0);
        // They take no room from the others.
        assert_eq!(plan.clusters[2], arrange_upright(0.667, &[asks[0], asks[2]]).clusters[1]);
    }
}
