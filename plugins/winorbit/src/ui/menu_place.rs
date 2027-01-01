//! Where menus go on the screen, and how high their rows are.
use orbit_core::{R, V2};

pub const ROW: f64 = 34.0;
pub const LINE: f64 = 11.0;
pub const PAD: f64 = 6.0;

/// Where a menu of this size goes: next to a point, or beside the row it belongs to.
pub fn spot(size: V2, at: V2, parent: Option<(R, R)>, vp: &R, s: f64) -> R {
    let edge = 10.0 * s;
    let (right, bottom) = (vp.w - edge, vp.h - edge);
    let (x, y) = match parent {
        // The first row lines up with the one that opened it. Slightly over its menu, so that
        // the pointer never crosses a gap.
        Some((menu, row)) => {
            let over = 3.0 * s;
            let beside = menu.right() - over;
            let x = if beside + size.x <= right { beside } else { menu.x + over - size.x };
            (x, (row.y - PAD * s).min(bottom - size.y))
        }
        None => (
            if at.x + size.x > right { (right - size.x).min(at.x) } else { at.x },
            if at.y + size.y > bottom { at.y - size.y } else { at.y },
        ),
    };
    R::new(x.max(edge), y.max(edge), size.x, size.y)
}

/// A long menu on a low screen has lower rows, so that all of it can be reached.
pub fn row_height(items: usize, lines: usize, room: f64) -> f64 {
    ((room - 20.0 - 2.0 * PAD - lines as f64 * LINE) / items.max(1) as f64).clamp(20.0, ROW)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_menus_get_lower_rows() {
        assert_eq!(row_height(15, 3, 1000.0), ROW);
        let row = row_height(20, 2, 560.0);
        assert!(row < ROW && 20.0 * row + 2.0 * LINE + 2.0 * PAD <= 540.01);
    }

    #[test]
    fn a_submenu_opens_on_the_side_with_room() {
        let vp = R::new(0.0, 0.0, 1000.0, 800.0);
        let size = V2 { x: 250.0, y: 300.0 };
        let beside = |x: f64, y: f64| {
            let menu = R::new(x, 100.0, 250.0, 680.0);
            (menu, spot(size, V2::default(), Some((menu, R::new(x + 6.0, y, 238.0, 34.0))), &vp, 1.0))
        };
        let (menu, sub) = beside(100.0, 200.0);
        assert!(sub.x > menu.x + 200.0 && sub.y == 194.0);
        let (menu, sub) = beside(740.0, 700.0);
        assert!(sub.right() < menu.x + 10.0 && sub.bottom() <= 790.0);
    }
}
