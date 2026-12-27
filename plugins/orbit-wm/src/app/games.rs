//! Windows that fill the screen by themselves are not to be touched while they do. What is ours to do about them is here.
use orbit_wm::core::command::Command;
use orbit_wm::core::config::Bind;
use orbit_wm::core::keys;

use super::*;
use crate::sys::focus;
use crate::sys::windows::Sort;

/// Many games open as a window and fill the screen some time later. A browser that does so for a video was there for longer.
const STARTING: Duration = Duration::from_secs(60);

impl App {
    /// Whether a window went from a window to the whole screen, or back, and is another sort of window now.
    pub(super) fn other_now(&mut self, w: Win, whole: bool) -> bool {
        if whole {
            // one that has come above all others while it is played is still the same, and so is one that was smaller for a
            // moment, as when its picture is set up anew: it would be made a tile, with a border, until it fills the screen again
            let less = !self.fills(w);
            let again = std::mem::replace(&mut self.less, less.then_some(w)) == Some(w);
            if less && again {
                crate::log(&format!("{} no longer fills the screen: tiled", crate::sys::windows::about(w).exe));
            }
            return less && again;
        }
        self.less = None;
        let game = || self.came.get(&w).is_some_and(|c| c.1 || c.0.elapsed() < STARTING);
        !self.model.full(w) && (self.model.floats(w) || game()) && self.sort(w) == Sort::Whole
    }

    pub(super) fn screens(&mut self) {
        let now = screens::all();
        let same = |a: &Model| a.monitors.len() == now.len() && a.monitors.iter().zip(&now).all(|(a, b)| (a.id, a.full, a.work, a.dpi) == (b.id, b.full, b.work, b.dpi));
        if same(&self.model) {
            return;
        }
        let told: Vec<String> = now.iter().map(|m| format!("{:?}", m.work)).collect();
        crate::log(&format!("the screens or the bars on them have changed: {}", told.join(", ")));
        // one that fills the screen by itself, by the old measure or the new, stays as it is. Forgetting where it was sent would
        // send it there again, out of the full screen
        let mut left: HashSet<Win> = self.sent.keys().copied().filter(|&w| self.busy(w)).collect();
        self.model.set_monitors(now);
        left.extend(self.sent.keys().copied().filter(|&w| self.busy(w)));
        self.sent.retain(|w, _| left.contains(w));
        self.apply(false);
    }

    /// In a full screen game the shortcut on the mouse is the game's, unless the config says otherwise.
    pub(super) fn mind_games(&mut self) {
        let w = focus::front();
        let game = !self.config.menu_in_games && if self.model.knows(w) { self.model.whole(w) } else { !focus::nobody() && w != self.window as Win && self.fills(w) };
        if game != self.in_game {
            self.in_game = game;
            self.set_keys();
        }
    }

    /// Whether a shortcut is to be left to the game that is played.
    pub(super) fn for_the_game(&self, b: &Bind) -> bool {
        self.in_game && keys::mouse(b.vk) && b.run.contains(&Command::Menu)
    }
}
