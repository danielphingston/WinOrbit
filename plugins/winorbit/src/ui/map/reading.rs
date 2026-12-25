//! Scrolling text files that fill most of the view.
use std::sync::Arc;

use orbit_core::V2;

use super::Map;

impl Map {
    /// Scrolls the text under this point. False if there is none, or nothing left that way.
    pub fn scroll_text(&mut self, p: V2, rows: f64) -> bool {
        if self.over_hud(p) {
            return false;
        }
        let now = self.now;
        let Some(path) = self.assets.reader.under(p, now) else { return false };
        self.assets.reader.scroll(&path, rows)
    }

    /// The text file being read, wherever the pointer is.
    pub fn open_text(&self) -> Option<Arc<str>> {
        self.assets.reader.current(self.now)
    }

    /// Takes hold of a scroll bar.
    pub fn grab_bar(&mut self, p: V2) -> bool {
        self.bar = if self.over_hud(p) { None } else { self.assets.reader.bar_under(p, self.now) };
        self.drag_bar(p)
    }

    pub fn drag_bar(&mut self, p: V2) -> bool {
        let Some(path) = &self.bar else { return false };
        self.assets.reader.drag_bar(path, p.y);
        true
    }
}
