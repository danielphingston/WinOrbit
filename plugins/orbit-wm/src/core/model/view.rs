//! Keeps the window with the focus in sight: where there is no room for a group its windows are icons, until one zooms in.
use super::*;
use crate::core::command::{Split, Zoom};
use crate::core::geom::Axis;
use crate::core::tree::ROOT;

/// What to do when the window with the focus has become an icon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::core) enum Seek {
    /// Zoom in as far as it takes to see it.
    Enter,
    /// Stay out here, with the icons selected. No window has the focus then.
    Park,
    /// Another one in sight will do.
    Near,
}

impl Model {
    /// False if the command is not about where windows are.
    pub fn run(&mut self, c: &Command) -> bool {
        let before = self.space().tree.zoom;
        let done = match c {
            Command::Zoom(Zoom::In) if self.parked() && self.space().full.is_none() => {
                self.open_icons();
                true
            }
            _ => self.act(c),
        };
        let stay = matches!(c, Command::Focus(_) | Command::FocusParent | Command::FocusChild | Command::Zoom(Zoom::Out | Zoom::Off));
        let s = self.space();
        if matches!(c, Command::Zoom(_)) {
            s.by_itself = false;
        } else if stay && s.by_itself && s.tree.zoom != before {
            s.tree.zoom_off(); // the focus has left what was zoomed into only to see it
        }
        self.keep_in_sight(if stay { Seek::Park } else { Seek::Enter });
        done
    }

    /// The icons of a group are selected, on the workspace in use.
    fn parked(&self) -> bool {
        self.spaces.get(self.here()).is_some_and(|s| s.parked && !s.lifted)
    }

    pub fn focused_window(&self) -> Option<Win> {
        self.spaces.get(self.here()).filter(|_| !self.parked())?.focused()
    }

    /// Gives the selected icons the whole screen.
    fn open_icons(&mut self) {
        let here = self.here().to_string();
        let Some(id) = self.spaces.get(&here).and_then(|s| self.icons_of(&here, s)) else { return };
        let s = self.space();
        s.tree.enter(id);
        s.parked = false;
        self.keep_in_sight(Seek::Near);
    }

    /// The icon tile that the window with the focus is in.
    fn icons_of(&self, name: &str, s: &Space) -> Option<crate::core::tree::Id> {
        self.layout(name, s).icons.iter().map(|i| i.id).find(|&id| s.tree.leads_into(id))
    }

    /// To be called after every change. `how` is for the workspace in use.
    pub(in crate::core) fn keep_in_sight(&mut self, how: Seek) {
        let names: Vec<String> = self.spaces.keys().filter(|n| *n != SCRATCHPAD).cloned().collect();
        for name in names {
            let how = if name == self.here() || how == Seek::Near { how } else { Seek::Enter };
            self.keep_on(&name, how);
        }
    }

    fn keep_on(&mut self, name: &str, how: Seek) {
        // each round goes deeper, down to a single window at most
        loop {
            let Some(s) = self.spaces.get(name).filter(|s| !s.lifted) else { return };
            let layout = self.layout(name, s);
            let icons = layout.icons.iter().map(|i| i.id).find(|&id| s.tree.leads_into(id));
            let near = layout.wins.last().map(|w| w.0);
            let Some(s) = self.spaces.get_mut(name) else { return };
            let Some(id) = icons else { return s.parked = false };
            if how == Seek::Park || s.parked {
                s.parked = true;
                return s.tree.settle_on(id);
            }
            match near.filter(|_| how == Seek::Near) {
                Some(w) => _ = s.tree.focus(w),
                None => {
                    s.tree.enter(id);
                    s.by_itself = true;
                }
            }
        }
    }

    /// The window is to be seen, wherever it is.
    pub(super) fn seek(&mut self, name: &str) {
        if let Some(s) = self.spaces.get_mut(name) {
            s.parked = false;
            if s.by_itself {
                s.tree.zoom_off();
            }
        }
        self.keep_in_sight(Seek::Enter);
    }

    /// Selects the tile there, or its icons, unless a floating window lies over it: for the wheel, which zooms where the
    /// pointer is.
    pub fn aim(&mut self, point: (i32, i32)) {
        if let Some(w) = self.under(point) {
            return self.focused(w);
        }
        let Some(m) = self.monitors.iter().position(|m| m.full.contains(point)) else { return };
        let shown = &self.monitors[m].shown;
        let Some(s) = self.spaces.get(shown).filter(|s| !self.covered(s, point)) else { return };
        let Some(id) = self.layout(shown, s).icons.iter().find(|i| i.rect.contains(point)).map(|i| i.id) else { return };
        self.at = m;
        let s = self.space();
        s.tree.settle_on(id);
        (s.lifted, s.parked) = (false, true);
    }

    fn covered(&self, s: &Space, point: (i32, i32)) -> bool {
        // one that fills the screen lies behind the tiles, unless it has the focus
        let over = |w: &Win| !self.whole(*w) || (s.lifted && s.floating.last() == Some(w));
        s.floating.iter().filter(|w| over(w)).any(|w| self.wins.get(w).is_some_and(|k| k.rect.contains(point)))
    }

    /// The tile there, unless a floating window lies over it.
    pub fn under(&self, point: (i32, i32)) -> Option<Win> {
        let shown = &self.monitors.iter().find(|m| m.full.contains(point))?.shown;
        let s = self.spaces.get(shown)?;
        let covered = self.covered(s, point);
        self.layout(shown, s).wins.into_iter().find(|(_, r)| !covered && r.contains(point)).map(|w| w.0)
    }

    /// Onto a workspace, with the focus of it.
    pub(super) fn put(&mut self, name: &str, win: Win, floating: bool) {
        let floating = floating || self.is_desktop(name);
        if let Some(s) = self.spaces.get_mut(name).filter(|s| s.parked && !floating) {
            s.tree.focus_deepest(); // it joins the icons
            s.parked = false;
        }
        let axis = self.spaces.get(name).filter(|_| !floating && self.split != Split::No).and_then(|s| self.longer(name, s));
        let golden = self.split == Split::Golden && axis.is_some();
        let Some(s) = self.spaces.get_mut(name) else { return };
        if axis.is_some() {
            s.tree.split(axis);
        }
        if floating { s.floating.push(win) } else { s.tree.insert(win) }
        if golden {
            s.tree.golden(win);
        }
        s.lifted = floating;
    }

    /// Which way to halve the tile with the focus: along its longer side. One after the other, they wind inwards in a spiral.
    fn longer(&self, name: &str, s: &Space) -> Option<Axis> {
        let on = s.tree.open_to_split()?;
        let mut all = s.clone();
        all.tree.zoom = ROOT; // its real size, however close it is
        loop {
            let layout = self.layout(name, &all);
            if let Some(r) = layout.wins.iter().find(|w| w.0 == on).map(|w| w.1) {
                return Some(if r.w >= r.h { Axis::Across } else { Axis::Down });
            }
            all.tree.zoom = layout.icons.iter().find(|i| i.wins.iter().any(|w| w.0 == on))?.id;
        }
    }
}
