//! What the shortcuts do to the tree: splitting, moving the focus and the windows, resizing.
use super::*;
use crate::core::arrange::Layout;
use crate::core::geom::Dir;

impl Tree {
    /// `split` on request of the user, which the next window follows also where it would split its tile by itself.
    pub fn choose(&mut self, axis: Option<Axis>) {
        self.split(axis);
        self.chosen = self.focus;
    }

    /// The window whose tile the next one may share. None if it has its place already: as a tab, next to a whole split, or
    /// where the user said.
    pub fn open_to_split(&self) -> Option<Win> {
        let (p, _) = self.seat(self.focus)?;
        let said = self.chosen == self.focus || (p != ROOT && self.kids(p).len() == 1);
        match self.nodes[&self.focus].kind {
            Kind::Win(w) if !said && self.tabs(p).is_none() => Some(w),
            _ => None,
        }
    }

    /// The next window opens beside (`Across`) or below (`Down`) the selected one. None: the other way than now.
    pub fn split(&mut self, axis: Option<Axis>) {
        let Some((p, i)) = self.seat(self.focus) else {
            return self.layout(&axis.map_or(Reshape::Turn, |a| Reshape::To(Shape::Split(Some(a)))));
        };
        let axis = axis.or(self.axis(p).map(Axis::other)).unwrap_or(Axis::Across);
        if self.kids(p).len() == 1 && self.tabs(p).is_none() {
            if let Some((a, ..)) = self.split_mut(p) {
                *a = axis;
            }
            return;
        }
        // Bound nesting depth so repeated `layout tabbed; split v` cannot grow unboundedly and stack-overflow.
        const MAX_DEPTH: usize = 64;
        let mut depth = 0usize;
        let mut cur = p;
        while let Some(up) = self.nodes.get(&cur).map(|n| n.parent).filter(|&u| u != NONE) {
            depth += 1;
            if depth >= MAX_DEPTH {
                return;
            }
            cur = up;
        }
        let (inner, share) = (self.focus, self.nodes[&self.focus].share);
        let outer = self.add(Kind::Split { axis, tabs: None, kids: vec![inner], last: inner });
        if let Some(n) = self.nodes.get_mut(&outer) {
            (n.parent, n.share) = (p, share);
        }
        if let Some(n) = self.nodes.get_mut(&inner) {
            (n.parent, n.share) = (outer, 1.0);
        }
        if let Some((_, kids, _)) = self.split_mut(p) {
            kids[i] = outer;
        }
        self.select(inner);
    }

    /// Gives the window the smaller part of a golden section, if it shares its split with one other.
    pub fn golden(&mut self, win: Win) {
        let Some((p, _)) = self.find(win).and_then(|id| self.seat(id)) else { return };
        if let [first, second] = *self.kids(p) {
            for (id, share) in [(first, 0.618), (second, 0.382)] {
                if let Some(n) = self.nodes.get_mut(&id) {
                    n.share = share;
                }
            }
        }
    }

    /// The child `dir` of the one at `i`, if the split runs that way.
    fn beside(&self, parent: Id, i: usize, dir: Dir) -> Option<Id> {
        if self.axis(parent)? != dir.axis() {
            return None;
        }
        let at = if dir.forward() { i + 1 } else { i.checked_sub(1)? };
        self.kids(parent).get(at).copied()
    }

    /// The closest neighbour of `id` that way: the ancestor of `id` it sits next to, and itself.
    fn neighbour(&self, mut id: Id, dir: Dir) -> Option<(Id, Id)> {
        loop {
            let (p, i) = self.seat(id)?;
            if let Some(n) = self.beside(p, i, dir) {
                return Some((id, n));
            }
            id = p;
        }
    }

    /// False at the edge of the workspace.
    pub fn focus_dir(&mut self, dir: Dir) -> bool {
        let Some((_, mut id)) = self.neighbour(self.focus, dir) else { return false };
        while let Some(axis) = self.axis(id) {
            let kids = self.kids(id);
            let near = if dir.forward() { kids.first() } else { kids.last() };
            match near {
                // of tabs the one that is seen
                Some(&near) if axis == dir.axis() && self.tabs(id).is_none() => id = near,
                _ => {
                    id = self.deepest(id);
                    break;
                }
            }
        }
        self.select(id);
        true
    }

    /// Moves what is selected, as i3 does. False at the edge of the workspace.
    pub fn move_dir(&mut self, dir: Dir) -> bool {
        let id = self.focus;
        let Some((p, i)) = self.seat(id) else { return false };
        if let Some(n) = self.beside(p, i, dir) {
            if let Some(axis) = self.axis(n) {
                // into the split next to it: at the near end, or beside what had the focus there
                self.detach(id);
                let kids = self.kids(n);
                let last = match self.nodes[&n].kind {
                    Kind::Split { last, .. } => kids.iter().position(|&k| k == last).map_or(kids.len(), |i| i + 1),
                    Kind::Win(_) => 0,
                };
                let at = if axis != dir.axis() { last } else if dir.forward() { 0 } else { kids.len() };
                self.attach(n, at, id);
            } else if let Some((_, kids, _)) = self.split_mut(p) {
                let j = if dir.forward() { i + 1 } else { i - 1 };
                kids.swap(i, j);
            }
        } else {
            // out of its split, to that side of it
            let mut child = p;
            let outside = loop {
                let Some((up, at)) = self.seat(child) else { break None };
                if self.axis(up) == Some(dir.axis()) {
                    break Some((up, at + dir.forward() as usize));
                }
                child = up;
            };
            if let Some((up, at)) = outside {
                self.detach(id);
                self.attach(up, at, id);
            } else if self.axis(ROOT) == Some(dir.axis()) || self.selected() == self.windows() {
                return false;
            } else {
                self.detach(id);
                let inner = self.wrap_root(dir.axis());
                self.attach(ROOT, dir.forward() as usize, id);
                self.tidy(inner);
            }
        }
        self.tidy(p);
        self.select(id);
        true
    }

    /// Everything becomes one child of a root that runs along `axis`.
    fn wrap_root(&mut self, axis: Axis) -> Id {
        let old = self.nodes[&ROOT].kind.clone();
        let inner = self.add(old);
        for k in self.kids(inner).to_vec() {
            if let Some(n) = self.nodes.get_mut(&k) {
                n.parent = inner;
            }
        }
        if let Some(n) = self.nodes.get_mut(&inner) {
            n.parent = ROOT;
        }
        if let Some(n) = self.nodes.get_mut(&ROOT) {
            n.kind = Kind::Split { axis, tabs: None, kids: vec![inner], last: inner };
        }
        inner
    }

    /// Other windows in the same places.
    pub fn rename(&mut self, new: &dyn Fn(Win) -> Win) {
        for n in self.nodes.values_mut() {
            if let Kind::Win(w) = &mut n.kind {
                *w = new(*w);
            }
        }
    }

    /// The two windows trade places.
    pub fn swap(&mut self, a: Win, b: Win) {
        let (Some(x), Some(y)) = (self.find(a), self.find(b)) else { return };
        for (id, win) in [(x, b), (y, a)] {
            if let Some(n) = self.nodes.get_mut(&id) {
                n.kind = Kind::Win(win);
            }
        }
        self.focus(a);
    }

    /// Moves the edge of `win` on that side outwards (or inwards), from where it is `now`. Returns the windows that have to get
    /// smaller for that, none if nothing lies there.
    pub fn resize(&mut self, win: Win, dir: Dir, by: Amount, now: &Layout) -> Option<Vec<Win>> {
        let mut from = self.find(win)?;
        // there is no edge between tabs
        let (id, n, p) = loop {
            let (id, n) = self.neighbour(from, dir)?;
            let (p, _) = self.seat(id)?;
            if self.tabs(p).is_none() {
                break (id, n, p);
            }
            from = p;
        };
        if !self.holds(self.zoom, p) {
            return None; // zoomed in, its edge is that of the screen
        }
        let by = match by {
            Amount::Percent(p) => p as f64 / 100.0,
            Amount::Pixels(px) => match now.room(p, dir.axis(), self.kids(p).len()) {
                ..=0 => return None, // it is behind another tab
                room => px as f64 / room as f64,
            },
        };
        // a window that needs more than its share has got it: then the edge is not where the shares say
        let room = now.room(p, dir.axis(), self.kids(p).len()).max(1) as f64;
        let real: Option<Vec<(Id, f64)>> = self.kids(p).iter().map(|&k| Some((k, now.place(k)?.along(dir.axis()) as f64 / room))).collect();
        // but for what was rounded to whole pixels
        let elsewhere = |r: &Vec<(Id, f64)>| r.iter().any(|(k, share)| (share - self.nodes[k].share).abs() * room > 2.0);
        for (k, share) in real.filter(elsewhere).into_iter().flatten() {
            if let Some(node) = self.nodes.get_mut(&k) {
                node.share = share;
            }
        }
        let (mine, theirs) = (self.nodes[&id].share, self.nodes[&n].share);
        let both = mine + theirs;
        if both <= 2.0 * LEAST {
            return None;
        }
        let new = (mine + by).clamp(LEAST, both - LEAST);
        for (id, share) in [(id, new), (n, both - new)] {
            if let Some(node) = self.nodes.get_mut(&id) {
                node.share = share;
            }
        }
        Some(self.behind(if by > 0.0 { n } else { id }).1)
    }
}
