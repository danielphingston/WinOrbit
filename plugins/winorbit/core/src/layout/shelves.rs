//! Groups of cards inside a block: games by collection, windows by workspace.
use super::{flow, grid};
use crate::geom::R;

/// What stands on shelves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cards {
    Covers,
    Windows,
}

impl Cards {
    /// Width by height of a card.
    pub fn aspect(self) -> f64 {
        match self {
            Cards::Covers => COVER,
            Cards::Windows => 1.6,
        }
    }

    /// How wide a shelf with `n` of them is next to others.
    fn weight(self, n: usize) -> f64 {
        match self {
            Cards::Covers => (n as f64).clamp(9.0, 60.0),
            Cards::Windows => (n as f64).clamp(2.0, 6.0),
        }
    }
}

/// Panels for groups of cards. Picks the number of rows that shows the smallest card largest.
pub fn shelves(counts: &[usize], area: R, gap: f64, cards: Cards) -> Vec<R> {
    if counts.is_empty() || area.w <= 0.0 || area.h <= 0.0 {
        return vec![R::default(); counts.len()];
    }
    let weights: Vec<f64> = counts.iter().map(|&n| cards.weight(n)).collect();
    let smallest = |rs: &[R]| {
        let cover = |(r, n): (&R, &usize)| grid(*n, shelf_body(*r), cards.aspect(), gap * 0.5, f64::MAX).first().map_or(0.0, |c| c.w);
        rs.iter().zip(counts).map(cover).fold(f64::MAX, f64::min)
    };
    (1..=counts.len())
        .map(|rows| flow(&weights, area, gap, rows))
        .max_by(|a, b| smallest(a).total_cmp(&smallest(b)))
        .unwrap_or_default()
}

/// Width by height of a game cover.
const COVER: f64 = 2.0 / 3.0;

/// Height of a shelf's title. The same on every shelf, so small ones stay readable.
/// `unit` is the length of one world unit in the space `r` is in.
pub fn shelf_title(r: R, unit: f64) -> f64 {
    (18.0 * unit).min(r.h * 0.26).min(r.w * 0.24)
}

pub fn shelf_body(r: R) -> R {
    let (t, m) = (shelf_title(r, 1.0), r.w.min(r.h) * 0.035);
    R::new(r.x + m, r.y + t, r.w - 2.0 * m, r.h - t - m)
}
