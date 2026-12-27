//! i3's `tabbed` and `stacked`: a split that shows one of its children at a time, under a strip with the titles of all.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tabs {
    /// The titles side by side.
    Tabbed,
    /// The titles one below the other.
    Stacked,
}

/// How a split shows its children.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// None: whichever way it was last split.
    Split(Option<Axis>),
    Tabs(Tabs),
}

/// What `layout ...` asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Reshape {
    To(Shape),
    /// Turns a split around. Tabs become a split again.
    Turn,
    /// The one after the present one, or else the first.
    Next(Vec<Shape>),
}

impl Tree {
    pub(in crate::core) fn tabs(&self, id: Id) -> Option<Tabs> {
        match self.nodes.get(&id)?.kind {
            Kind::Split { tabs, .. } => tabs,
            Kind::Win(_) => None,
        }
    }

    /// The child that had the focus last. Of tabs it is the one that is seen.
    pub(in crate::core) fn current(&self, id: Id) -> Option<Id> {
        match &self.nodes.get(&id)?.kind {
            Kind::Split { kids, last, .. } => kids.iter().find(|k| *k == last).or(kids.first()).copied(),
            Kind::Win(_) => None,
        }
    }

    /// The window to go to for a tab, and how many there are behind it.
    pub(in crate::core) fn behind(&self, id: Id) -> (Option<Win>, usize) {
        let mut wins = vec![];
        self.below(id, &mut wins);
        let Kind::Win(w) = self.nodes[&self.deepest(id)].kind else { return (None, 0) };
        (Some(w), wins.len())
    }

    /// Every window below `id` that no other tab covers.
    pub(super) fn uncovered(&self, id: Id, out: &mut Vec<Win>) {
        match self.nodes.get(&id).map(|n| &n.kind) {
            Some(Kind::Win(w)) => out.push(*w),
            Some(Kind::Split { tabs: Some(_), .. }) => self.current(id).into_iter().for_each(|k| self.uncovered(k, out)),
            Some(Kind::Split { kids, .. }) => kids.iter().for_each(|&k| self.uncovered(k, out)),
            None => {}
        }
    }

    /// Changes how the split that holds the selected window shows its children.
    pub fn layout(&mut self, how: &Reshape) {
        let p = self.seat(self.focus).map_or(ROOT, |s| s.0);
        let Some(Kind::Split { axis, tabs, .. }) = self.nodes.get_mut(&p).map(|n| &mut n.kind) else { return };
        let to = match how {
            Reshape::To(s) => *s,
            Reshape::Turn => Shape::Split(tabs.is_none().then_some(axis.other())),
            Reshape::Next(all) => {
                let is = |s: &Shape| match s {
                    Shape::Split(a) => tabs.is_none() && a.is_none_or(|a| a == *axis),
                    Shape::Tabs(t) => *tabs == Some(*t),
                };
                let at = all.iter().position(is).map_or(0, |i| (i + 1) % all.len());
                let Some(&s) = all.get(at) else { return };
                s
            }
        };
        match to {
            Shape::Split(a) => (*axis, *tabs) = (a.unwrap_or(*axis), None),
            Shape::Tabs(t) => *tabs = Some(t),
        }
    }
}
