//! Placing the items and shelves inside one cluster.
use orbit_core::layout::{self, TITLE_H};
use orbit_core::{Spring, SpringRect, View, R};

use super::{Cluster, Item, Shelf, Spec};

impl Cluster {
    pub(super) fn sync_items(&mut self, specs: Vec<Spec>, view: View) {
        let g = self.goal;
        let area = R::new(g.x + 12.0, g.y + TITLE_H + 4.0, g.w - 24.0, g.h - TITLE_H - 16.0);
        let n = specs.len();
        let cells = match &*self.id {
            "windows" => layout::wide_grid(n, area, 1.6, 12.0, 520.0, 1.35),
            "apps" if view != View::Spectra => layout::tiered(n, area, 7.0),
            "apps" => layout::grid(n, area, 0.95, 7.0, 90.0),
            "games" => self.arrange_shelves(&specs, area),
            "places" => layout::wide_grid(n, area, 1.0, 5.0, 90.0, 1.4),
            "settings" => layout::wide_grid(n, area, 1.25, 6.0, 90.0, 1.3),
            _ if self.is_dock() => vec![g.inset(8.0)],
            "recent" => layout::wide_grid(n, area, 3.4, 6.0, area.w, 1.8),
            _ => layout::wide_grid(n, area, 1.5, 10.0, 300.0, 1.3),
        };
        for i in &mut self.items {
            i.leaving = true;
        }
        let first = self.items.is_empty();
        let mut next = Vec::with_capacity(n);
        for (k, (spec, goal)) in specs.into_iter().zip(cells).enumerate() {
            match self.items.iter().position(|i| i.spec.thing == spec.thing && i.spec.shelf == spec.shelf) {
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
        self.id.starts_with("dock:")
    }

    /// Lays out the shelves and returns a cell for every item. Items come sorted by shelf.
    fn arrange_shelves(&mut self, specs: &[Spec], area: R) -> Vec<R> {
        let groups: Vec<&[Spec]> = specs.chunk_by(|a, b| a.shelf == b.shelf).collect();
        let counts: Vec<usize> = groups.iter().map(|g| g.len()).collect();
        let rects = layout::shelves(&counts, area, 9.0);
        let old = std::mem::take(&mut self.shelves);
        let mut cells = Vec::with_capacity(specs.len());
        for (g, goal) in groups.iter().zip(rects) {
            let id = g[0].shelf.clone().unwrap_or_default();
            let place = old.iter().find(|s| s.id == id).map_or(SpringRect::at(goal), |s| s.place);
            let title = id.split_once(':').map_or(&*id, |p| p.1).to_string();
            self.shelves.push(Shelf { id, title, count: g.len(), place, goal });
            let body = layout::shelf_body(goal);
            cells.extend(layout::grid(g.len(), body, layout::COVER, body.w * 0.012, body.h * layout::COVER));
        }
        cells
    }
}
