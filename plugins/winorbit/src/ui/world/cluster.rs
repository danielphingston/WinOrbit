//! Placing the items and shelves inside one cluster.
use orbit_core::layout::{self, Cards, COVER, TITLE_H};
use orbit_core::{Spring, SpringRect, R};

use super::{Body, Cluster, Fill, Item, Shelf, Spec, Thing};
use crate::sys::windows::{Space, Win};

fn window(s: &Spec) -> Option<&Win> {
    match &s.body {
        Body::Window(w) => Some(w),
        _ => None,
    }
}

fn space(s: &Spec) -> Option<&Space> {
    window(s)?.space.as_ref()
}

/// Where a part `r` of the screen is in a picture of that screen.
pub fn reduced(r: R, screen: R, picture: R) -> R {
    if screen.w <= 0.0 || screen.h <= 0.0 {
        return picture;
    }
    let k = picture.w / screen.w;
    R::new(picture.x + (r.x - screen.x) * k, picture.y + (r.y - screen.y) * k, r.w * k, r.h * k)
}

impl Cluster {
    pub(super) fn sync_items(&mut self, specs: Vec<Spec>) {
        let g = self.goal;
        let area = R::new(g.x + 12.0, g.y + TITLE_H + 4.0, g.w - 24.0, g.h - TITLE_H - 16.0);
        let n = specs.len();
        if !matches!(self.fill, Fill::Shelves(_)) {
            self.shelves.clear(); // the windows are on some only while they are tiled
        }
        let cells = match self.fill {
            Fill::Grid { aspect, gap, max_w, stretch } => layout::wide_grid(n, area, aspect, gap, max_w, stretch),
            Fill::Tiered { gap } => layout::tiered(n, area, gap),
            Fill::Shelves(cards) => self.arrange_shelves(&specs, area, cards),
            Fill::Single => vec![g.inset(8.0)],
            Fill::Widget => vec![],
        };
        for i in &mut self.items {
            i.leaving = true;
        }
        let first = self.items.is_empty();
        let mut next = Vec::with_capacity(n);
        for (k, (spec, goal)) in specs.into_iter().zip(cells).enumerate() {
            // A game can be on several shelves. A window is on one, and its card glides along when that changes.
            let same = |i: &Item| i.spec.shelf == spec.shelf || matches!(spec.thing, Thing::Window(_));
            match self.items.iter().position(|i| i.spec.thing == spec.thing && same(i)) {
                Some(p) => {
                    let mut i = self.items.swap_remove(p);
                    (i.spec, i.goal, i.leaving) = (spec, goal, false);
                    next.push(i);
                }
                None => next.push(Item {
                    spec,
                    place: SpringRect::at(goal),
                    goal,
                    show: Spring::at(0.0),
                    delay: if first { (k as f64 * 0.012).min(0.35) } else { 0.0 },
                    leaving: false,
                    lit: Spring::at(1.0),
                    lit_goal: 1.0,
                }),
            }
        }
        next.append(&mut self.items); // still fading out
        self.items = next;
    }

    pub fn is_dock(&self) -> bool {
        self.fill == Fill::Single
    }

    pub fn is_widget(&self) -> bool {
        self.fill == Fill::Widget
    }

    /// Lays out the shelves and returns a cell for every item. Items come sorted by shelf.
    fn arrange_shelves(&mut self, specs: &[Spec], area: R, cards: Cards) -> Vec<R> {
        let groups: Vec<&[Spec]> = specs.chunk_by(|a, b| a.shelf == b.shelf).collect();
        let counts: Vec<usize> = groups.iter().map(|g| g.len()).collect();
        let rects = layout::shelves(&counts, area, 9.0, cards);
        let old = std::mem::take(&mut self.shelves);
        let mut cells = Vec::with_capacity(specs.len());
        for (g, goal) in groups.iter().zip(rects) {
            let id = g[0].shelf.clone().unwrap_or_default();
            let place = old.iter().find(|s| s.id == id).map_or(SpringRect::at(goal), |s| s.place);
            let title = id.split_once(':').map_or(&*id, |p| p.1).to_string();
            let screen = space(&g[0]).map(|s| s.screen);
            let shelf = Shelf { id, title, count: g.len(), place, goal, screen };
            let (body, picture) = (layout::shelf_body(goal), shelf.picture());
            self.shelves.push(shelf);
            if let Some((from, to)) = screen.zip(picture) {
                cells.extend(g.iter().map(|s| window(s).map_or(to, |w| reduced(w.seen(), from, to))));
                continue;
            }
            let gap = body.w * 0.012;
            cells.extend(match cards {
                Cards::Covers => layout::grid(g.len(), body, COVER, gap, body.h * COVER),
                Cards::Screens(_) => layout::wide_grid(g.len(), body, 1.6, gap, body.h * 1.6, 1.35),
            });
        }
        cells
    }
}
