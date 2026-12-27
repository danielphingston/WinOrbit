//! i3's scratchpad: windows put aside on a workspace that is never shown, and fetched as floating ones when they are needed.
use super::*;

/// i3's own name for it. No other workspace may start with `__`.
pub const SCRATCHPAD: &str = "__i3_scratch";

impl Model {
    fn aside(&self, win: Win) -> bool {
        self.wins.get(&win).is_some_and(|k| k.scratch)
    }

    /// Puts a window aside. It belongs to the scratchpad from now on, until it is tiled again.
    pub(super) fn stash(&mut self, win: Win) {
        let Some(name) = self.space_of(win).filter(|s| *s != SCRATCHPAD).map(str::to_string) else { return };
        if let (Some(s), Some(k)) = (self.spaces.get_mut(&name), self.wins.get_mut(&win)) {
            k.scratch = true;
            if s.tree.remove(win) {
                s.floating.insert(0, win); // at the back, so that the focus stays with the tiles
                let work = self.monitors[s.monitor].work;
                k.rect = Rect::new(0, 0, work.w / 2, work.h * 3 / 4).centred_in(&work);
            }
        }
        self.send(win, SCRATCHPAD);
    }

    /// Brings a window to the workspace in use and gives it the focus.
    pub(super) fn fetch(&mut self, win: Win) {
        self.leave_game();
        let (here, work) = (self.here().to_string(), self.monitors[self.at].work);
        if let Some(k) = self.wins.get_mut(&win) {
            if !work.contains(k.rect.middle()) {
                k.rect = k.rect.centred_in(&work);
            }
        }
        self.send(win, &here);
        let s = self.space();
        s.floating.retain(|&w| w != win);
        s.floating.push(win);
        s.lifted = true;
    }

    /// `scratchpad show`: hides the one with the focus, or else shows one. Again and again, all of them take turns.
    pub(super) fn scratchpad(&mut self) {
        if let Some(w) = self.focused_window().filter(|&w| self.aside(w)) {
            return self.stash(w);
        }
        let of = |s: &Space| s.floating.iter().rev().copied().find(|&w| self.aside(w));
        let here = self.spaces.get(self.here()).and_then(of);
        let elsewhere = || self.spaces.iter().filter(|(n, _)| *n != SCRATCHPAD).find_map(|(_, s)| of(s));
        let waiting = || self.spaces.get(SCRATCHPAD)?.floating.first().copied();
        if let Some(w) = here.or_else(elsewhere).or_else(waiting) {
            self.fetch(w);
        }
    }

    /// `scratchpad show` for a certain window.
    pub(super) fn scratchpad_of(&mut self, win: Win) {
        if self.aside(win) {
            if self.space_of(win) == Some(self.here()) { self.stash(win) } else { self.fetch(win) }
        }
    }
}
