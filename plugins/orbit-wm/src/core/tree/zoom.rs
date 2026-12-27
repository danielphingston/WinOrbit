//! Zooming into a part of the tree, which then has the screen to itself, down to a single window.
use super::*;

impl Tree {
    /// Whether `inner` is `outer` or lies somewhere in it.
    pub(in crate::core) fn holds(&self, outer: Id, mut inner: Id) -> bool {
        while inner != outer {
            let Some((p, _)) = self.seat(inner) else { return false };
            inner = p;
        }
        true
    }

    /// Out again as far as it takes to see what is selected.
    pub(super) fn widen(&mut self) {
        while !self.holds(self.zoom, self.focus) {
            self.zoom = self.seat(self.zoom).map_or(ROOT, |s| s.0);
        }
    }

    /// The focus is below `id`, or would be there once a window is picked.
    pub fn leads_into(&self, id: Id) -> bool {
        self.holds(id, self.deepest(self.focus))
    }

    /// Selects `id` as a whole, unless something larger around it is.
    pub fn settle_on(&mut self, id: Id) {
        if !self.holds(self.focus, id) || !self.leads_into(id) {
            self.select(id);
        }
    }

    pub fn focus_deepest(&mut self) {
        self.select(self.deepest(self.focus));
    }

    /// Zooms into `id`, down to a window.
    pub fn enter(&mut self, id: Id) {
        if !self.leads_into(id) {
            self.select(id);
        }
        self.zoom = id;
        self.focus_deepest();
    }

    /// The windows that are not zoomed away or behind another tab.
    pub fn seen(&self) -> Vec<Win> {
        let mut out = vec![];
        self.uncovered(self.zoom, &mut out);
        out
    }

    /// One split closer to the window with the focus. False if it fills the screen already.
    pub fn zoom_in(&mut self) -> bool {
        let to = self.deepest(self.focus);
        if to == self.zoom || self.is_empty() {
            return false;
        }
        // a split of one looks the same as what is in it
        while self.zoom != to {
            let next = self.kids(self.zoom).iter().copied().find(|&k| self.holds(k, to));
            let Some(next) = next else { break };
            let same = self.kids(self.zoom).len() == 1;
            self.zoom = next;
            if !same {
                break;
            }
        }
        if !self.holds(self.zoom, self.focus) {
            self.select(to);
        }
        true
    }

    /// False if the whole workspace is seen already.
    pub fn zoom_out(&mut self) -> bool {
        if self.zoom == ROOT {
            return false;
        }
        loop {
            self.zoom = self.seat(self.zoom).map_or(ROOT, |s| s.0);
            if self.zoom == ROOT || self.kids(self.zoom).len() > 1 {
                return true;
            }
        }
    }

    pub fn zoom_off(&mut self) {
        self.zoom = ROOT;
    }
}
