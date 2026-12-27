//! The windows of one workspace as i3 keeps them: a tree of splits with windows as its leaves.
mod moves;
mod tabs;
mod zoom;

use std::collections::BTreeMap;

use super::geom::Axis;
pub use tabs::{Reshape, Shape, Tabs};

pub type Win = isize;
pub type Id = u32;

/// The outermost split. It is always there, also without windows.
pub const ROOT: Id = 1;
const NONE: Id = 0;
/// No side of a split gets smaller than this part of it.
const LEAST: f64 = 0.05;

#[derive(Debug, Clone)]
pub(in crate::core) enum Kind {
    Win(Win),
    /// `last` is the child that had the focus last. `axis` is how it is split, or was before it had tabs.
    Split { axis: Axis, tabs: Option<Tabs>, kids: Vec<Id>, last: Id },
}

#[derive(Debug, Clone)]
pub(in crate::core) struct Node {
    parent: Id,
    /// Its part of the parent's length. Those of all children add up to 1.
    pub(in crate::core) share: f64,
    pub(in crate::core) kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amount {
    Pixels(i32),
    Percent(i32),
}

#[derive(Debug, Clone)]
pub struct Tree {
    pub(in crate::core) nodes: BTreeMap<Id, Node>,
    next: Id,
    /// A window, or a split after `focus parent`.
    focus: Id,
    /// The part that fills the screen. What is selected is always in it.
    pub(in crate::core) zoom: Id,
    /// The window that the user has chosen a split for, until something opens there.
    chosen: Id,
}

impl Default for Tree {
    fn default() -> Self {
        let root = Node { parent: NONE, share: 1.0, kind: Kind::Split { axis: Axis::Across, tabs: None, kids: vec![], last: NONE } };
        Self { nodes: BTreeMap::from([(ROOT, root)]), next: ROOT + 1, focus: ROOT, zoom: ROOT, chosen: NONE }
    }
}

impl Tree {
    pub(super) fn kids(&self, id: Id) -> &[Id] {
        match self.nodes.get(&id).map(|n| &n.kind) {
            Some(Kind::Split { kids, .. }) => kids,
            _ => &[],
        }
    }

    /// The way from one child to the next. That between tabs is the one their titles run.
    pub(super) fn axis(&self, id: Id) -> Option<Axis> {
        match self.nodes.get(&id)?.kind {
            Kind::Split { tabs: Some(Tabs::Tabbed), .. } => Some(Axis::Across),
            Kind::Split { tabs: Some(Tabs::Stacked), .. } => Some(Axis::Down),
            Kind::Split { axis, .. } => Some(axis),
            Kind::Win(_) => None,
        }
    }

    fn split_mut(&mut self, id: Id) -> Option<(&mut Axis, &mut Vec<Id>, &mut Id)> {
        match &mut self.nodes.get_mut(&id)?.kind {
            Kind::Split { axis, kids, last, .. } => Some((axis, kids, last)),
            Kind::Win(_) => None,
        }
    }

    /// The parent and the place among its children. None for the root.
    fn seat(&self, id: Id) -> Option<(Id, usize)> {
        let p = self.nodes.get(&id)?.parent;
        Some((p, self.kids(p).iter().position(|&k| k == id)?))
    }

    fn add(&mut self, kind: Kind) -> Id {
        let id = self.next;
        self.next += 1;
        self.nodes.insert(id, Node { parent: NONE, share: 1.0, kind });
        id
    }

    /// Every window below `id`, in reading order.
    fn below(&self, id: Id, out: &mut Vec<Win>) {
        match self.nodes.get(&id).map(|n| &n.kind) {
            Some(Kind::Win(w)) => out.push(*w),
            Some(Kind::Split { kids, .. }) => kids.iter().for_each(|&k| self.below(k, out)),
            None => {}
        }
    }

    pub fn windows(&self) -> Vec<Win> {
        let mut out = vec![];
        self.below(ROOT, &mut out);
        out
    }

    /// The windows of what is selected: one, or all of a split after `focus parent`.
    pub fn selected(&self) -> Vec<Win> {
        let mut out = vec![];
        self.below(self.focus, &mut out);
        out
    }

    pub fn is_empty(&self) -> bool {
        self.kids(ROOT).is_empty()
    }

    pub fn find(&self, win: Win) -> Option<Id> {
        self.nodes.iter().find(|(_, n)| matches!(n.kind, Kind::Win(w) if w == win)).map(|(&id, _)| id)
    }

    /// The window that had the focus last below `id`, or `id` itself if there is none.
    fn deepest(&self, mut id: Id) -> Id {
        while let Some(k) = self.current(id) {
            id = k;
        }
        id
    }

    pub fn focused(&self) -> Option<Win> {
        match self.nodes.get(&self.deepest(self.focus))?.kind {
            Kind::Win(w) => Some(w),
            Kind::Split { .. } => None,
        }
    }

    fn select(&mut self, id: Id) {
        self.focus = id;
        let mut at = id;
        while let Some((p, _)) = self.seat(at) {
            if let Some((_, _, last)) = self.split_mut(p) {
                *last = at;
            }
            at = p;
        }
        self.widen();
    }

    pub fn focus(&mut self, win: Win) -> bool {
        // a split selected with `focus parent` stays selected while the focus is inside it
        if self.focused() == Some(win) {
            return true;
        }
        self.find(win).map(|id| self.select(id)).is_some()
    }

    pub fn focus_parent(&mut self) {
        if let Some((p, _)) = self.seat(self.focus) {
            self.focus = p;
            self.widen();
        }
    }

    pub fn focus_child(&mut self) {
        if let Some(id) = self.current(self.focus) {
            self.focus = id;
        }
    }

    /// Puts `id` in as child number `at`, with the same share as the others have on average.
    fn attach(&mut self, parent: Id, at: usize, id: Id) {
        let kids = self.kids(parent).to_vec();
        let share = 1.0 / (kids.len() + 1) as f64;
        for k in kids {
            if let Some(n) = self.nodes.get_mut(&k) {
                n.share *= 1.0 - share;
            }
        }
        if let Some((_, kids, _)) = self.split_mut(parent) {
            kids.insert(at.min(kids.len()), id);
        }
        if let Some(n) = self.nodes.get_mut(&id) {
            (n.parent, n.share) = (parent, share);
        }
    }

    /// Takes `id` out of its split, which may be left empty: see `tidy`.
    fn detach(&mut self, id: Id) {
        let Some((p, i)) = self.seat(id) else { return };
        let rest = 1.0 - self.nodes[&id].share;
        if let Some((_, kids, last)) = self.split_mut(p) {
            kids.remove(i);
            if *last == id {
                *last = kids.get(i.saturating_sub(1)).copied().unwrap_or(NONE);
            }
        }
        for k in self.kids(p).to_vec() {
            if let Some(n) = self.nodes.get_mut(&k) {
                n.share /= rest.max(1e-6);
            }
        }
    }

    /// Removes splits that hold nothing or only one thing, from `id` up.
    fn tidy(&mut self, mut id: Id) {
        while id != ROOT && self.axis(id).is_some() {
            let Some((p, i)) = self.seat(id) else { break };
            match *self.kids(id) {
                [] => self.detach(id),
                [only] => {
                    let share = self.nodes[&id].share;
                    if let Some(n) = self.nodes.get_mut(&only) {
                        (n.parent, n.share) = (p, share);
                    }
                    if let Some((_, kids, last)) = self.split_mut(p) {
                        kids[i] = only;
                        if *last == id {
                            *last = only;
                        }
                    }
                    if self.focus == id {
                        self.focus = only;
                    }
                    if self.zoom == id {
                        self.zoom = only;
                    }
                }
                _ => break,
            }
            self.nodes.remove(&id);
            id = p;
        }
        if self.is_empty() {
            self.nodes.insert(ROOT, Tree::default().nodes[&ROOT].clone()); // the next window does not open as a tab
        }
        if let [only] = *self.kids(ROOT) {
            // one tab with a split in it is not the same as the split
            if self.axis(only).is_some() && self.tabs(ROOT).is_none() {
                let Some(node) = self.nodes.remove(&only) else { return };
                if let Some(root) = self.nodes.get_mut(&ROOT) {
                    root.kind = node.kind;
                }
                for k in self.kids(ROOT).to_vec() {
                    if let Some(n) = self.nodes.get_mut(&k) {
                        n.parent = ROOT;
                    }
                }
                if self.focus == only {
                    self.focus = ROOT;
                }
                if self.zoom == only {
                    self.zoom = ROOT;
                }
            }
        }
        if !self.nodes.contains_key(&self.focus) {
            self.focus = self.deepest(ROOT);
        }
        self.widen();
    }

    /// Opens a window next to the selected one, which it takes the focus from.
    pub fn insert(&mut self, win: Win) {
        let (parent, at) = self.seat(self.focus).map_or((ROOT, self.kids(ROOT).len()), |(p, i)| (p, i + 1));
        let id = self.add(Kind::Win(win));
        self.attach(parent, at, id);
        self.chosen = NONE;
        self.select(id);
    }

    pub fn remove(&mut self, win: Win) -> bool {
        let Some(id) = self.find(win) else { return false };
        let parent = self.nodes[&id].parent;
        if self.zoom == id {
            self.zoom = parent;
        }
        self.detach(id);
        self.nodes.remove(&id);
        self.tidy(parent);
        true
    }

}

#[cfg(test)]
mod tests;
