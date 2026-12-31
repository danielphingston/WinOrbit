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
        let Some(path) = self.assets.reader.under(p) else { return false };
        self.assets.reader.scroll(&path, rows)
    }

    /// Whether there is a text to scroll at this point.
    pub fn reads(&self, p: V2) -> bool {
        !self.over_hud(p) && self.assets.reader.under(p).is_some()
    }

    /// Moves the text along with a finger that went down by `dy`.
    pub fn drag_text(&mut self, p: V2, dy: f64) {
        if let Some(path) = self.assets.reader.under(p) {
            self.assets.reader.drag(&path, dy);
        }
    }

    /// The text file being read, wherever the pointer is.
    pub fn open_text(&self) -> Option<Arc<str>> {
        self.assets.reader.current()
    }

    /// Takes hold of a scroll bar.
    pub fn grab_bar(&mut self, p: V2) -> bool {
        self.bar = if self.over_hud(p) { None } else { self.assets.reader.bar_under(p) };
        self.drag_bar(p)
    }

    pub fn drag_bar(&mut self, p: V2) -> bool {
        let Some(path) = &self.bar else { return false };
        self.assets.reader.drag_bar(path, p.y);
        true
    }
}
