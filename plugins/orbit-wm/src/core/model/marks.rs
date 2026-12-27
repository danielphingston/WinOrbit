//! i3's marks: names that the user gives to windows, to go back to them or to say where another window should go.
use super::*;

impl Model {
    pub fn marks(&self, win: Win) -> &[String] {
        self.wins.get(&win).map_or(&[], |k| &k.marks)
    }

    fn marked(&self, name: &str) -> Option<Win> {
        self.wins.iter().find(|(_, k)| k.marks.iter().any(|m| m == name)).map(|(&w, _)| w)
    }

    /// The windows that `[...]` in front of a command means, in the order in which they opened.
    pub fn chosen(&self, when: &Criteria) -> Vec<Win> {
        let mut all: Vec<(u64, Win)> = self.wins.iter().filter(|(_, k)| when.fits(&k.about, &k.marks)).map(|(&w, k)| (k.nth, w)).collect();
        all.sort_unstable();
        all.into_iter().map(|w| w.1).collect()
    }

    /// Titles change, and `[title=...]` means the present one.
    pub fn retitle(&mut self, win: Win, title: String) {
        if let Some(k) = self.wins.get_mut(&win) {
            k.about.title = title;
        }
    }

    /// A mark is on one window only: it leaves the one that had it.
    pub(super) fn mark(&mut self, win: Win, name: &str, add: bool, toggle: bool) {
        let had = self.marked(name) == Some(win);
        self.unmark(None, Some(name));
        let Some(k) = self.wins.get_mut(&win) else { return };
        if had && toggle {
            return;
        }
        if !add {
            k.marks.clear();
        }
        k.marks.push(name.to_string());
    }

    /// None for the window: all of them. None for the name: all marks.
    pub(super) fn unmark(&mut self, win: Option<Win>, name: Option<&str>) {
        for (_, k) in self.wins.iter_mut().filter(|(w, _)| win.is_none_or(|x| x == **w)) {
            k.marks.retain(|m| name.is_some_and(|n| n != m));
        }
    }

    /// Next to the marked window. A floating one only goes to its workspace.
    pub(super) fn send_to_mark(&mut self, win: Win, name: &str) {
        let Some(to) = self.marked(name).filter(|&t| t != win) else { return };
        let Some(space) = self.space_of(to).map(str::to_string) else { return };
        if space == SCRATCHPAD {
            return self.stash(win);
        }
        if self.floats(win) || self.floats(to) {
            return self.send(win, &space);
        }
        let Some(from) = self.space_of(win).map(str::to_string) else { return };
        if let Some(s) = self.spaces.get_mut(&from) {
            s.tree.remove(win);
            s.full = s.full.filter(|&w| w != win);
        }
        if let Some(s) = self.spaces.get_mut(&space) {
            s.tree.focus(to);
        }
        self.put(&space, win, false);
        if let Some(k) = self.wins.get_mut(&win) {
            k.space = space;
        }
        self.prune();
    }

    /// The two trade everything about where they are. On one workspace the focus goes along.
    pub(super) fn swap_with_mark(&mut self, win: Win, name: &str) {
        let Some(other) = self.marked(name).filter(|&t| t != win) else { return };
        if [win, other].iter().any(|&w| self.space_of(w).is_some_and(of_a_game)) {
            return;
        }
        let focused = self.focused_window();
        for s in self.spaces.values_mut() {
            s.trade(win, other);
        }
        let (Some(mut a), Some(mut b)) = (self.wins.remove(&win), self.wins.remove(&other)) else { return };
        std::mem::swap(&mut a.space, &mut b.space);
        std::mem::swap(&mut a.rect, &mut b.rect);
        std::mem::swap(&mut a.scratch, &mut b.scratch);
        let together = a.space == b.space;
        self.wins.extend([(win, a), (other, b)]);
        if let Some(w) = focused.filter(|w| together && (*w == win || *w == other)) {
            self.focused(w);
        }
    }
}

impl Space {
    fn trade(&mut self, a: Win, b: Win) {
        let new = |w: Win| if w == a { b } else if w == b { a } else { w };
        self.tree.rename(&new);
        self.floating.iter_mut().for_each(|w| *w = new(*w));
        self.full = self.full.map(new);
    }
}
