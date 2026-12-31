//! Where the user has put the blocks.
use super::Config;
use crate::geom::R;

impl Config {
    /// The layout that places are kept for. A tablet held upright has its own ones.
    pub fn layout(&self, upright: bool) -> String {
        if upright { format!("{} upright", self.view.label()) } else { self.view.label().into() }
    }

    /// Where the user put a block in the current layout.
    pub fn place_of(&self, id: &str, upright: bool) -> Option<R> {
        let [x, y, w, h] = *self.placed.get(&self.layout(upright))?.get(id)?;
        ([x, y, w, h].iter().all(|v| v.is_finite()) && w > 0.0 && h > 0.0).then(|| R::new(x, y, w, h))
    }

    /// Forgets where the user put a block. False if it was never moved.
    pub fn unplace(&mut self, id: &str, upright: bool) -> bool {
        self.placed.get_mut(&self.layout(upright)).is_some_and(|m| m.remove(id).is_some())
    }

    pub fn place(&mut self, id: &str, r: R, upright: bool) {
        let at = [r.x, r.y, r.w, r.h].map(|v| (v * 10.0).round() / 10.0);
        self.placed.entry(self.layout(upright)).or_default().insert(id.into(), at);
    }
}
