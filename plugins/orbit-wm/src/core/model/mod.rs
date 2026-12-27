//! The whole desktop: workspaces, their windows, and what the commands do to them.
mod commands;
mod marks;
mod scratch;

use std::collections::{BTreeMap, HashMap};

use super::command::{Command, Set, Where};
use super::config::{Config, Look};
use super::geom::{Axis, Rect};
use super::monitors::Monitor;
use super::rules::{About, Criteria, Rule};
use super::tree::{ROOT, Tree, Win};
pub use scratch::SCRATCHPAD;

#[derive(Debug, Clone, Default)]
pub struct Space {
    pub tree: Tree,
    /// The one with the focus last comes last.
    pub floating: Vec<Win>,
    /// The focus is with the floating windows.
    pub(in crate::core) lifted: bool,
    pub(in crate::core) full: Option<Win>,
    pub(in crate::core) monitor: usize,
}

impl Space {
    pub(in crate::core) fn on(monitor: usize) -> Self {
        Self { monitor, ..Self::default() }
    }

    pub fn windows(&self) -> Vec<Win> {
        self.tree.windows().into_iter().chain(self.floating.iter().copied()).collect()
    }

    fn focused(&self) -> Option<Win> {
        let top = self.floating.last().copied();
        if self.lifted || self.tree.is_empty() { top.or_else(|| self.tree.focused()) } else { self.tree.focused() }
    }
}

#[derive(Debug, Clone)]
pub(in crate::core) struct Known {
    pub(in crate::core) space: String,
    /// Where it is, or was last, as a floating window.
    pub(in crate::core) rect: Rect,
    /// The smallest size it has shown it takes, zeros if unknown.
    pub(in crate::core) min: [i32; 2],
    /// It belongs to the scratchpad, shown or not.
    scratch: bool,
    marks: Vec<String>,
    about: About,
    /// How many opened before it.
    nth: u64,
}

/// A window that has just appeared.
#[derive(Debug, Clone, Default)]
pub struct Arrival {
    pub win: Win,
    pub about: About,
    pub rect: Rect,
    pub floating: bool,
    /// The window it belongs to, as a dialog does. It opens on the same workspace.
    pub owner: Win,
    /// The screen it is on. None: it goes where the focus is.
    pub monitor: Option<isize>,
}

#[derive(Debug, Default)]
pub struct Model {
    pub monitors: Vec<Monitor>,
    pub(in crate::core) spaces: BTreeMap<String, Space>,
    /// The screen in use.
    pub(in crate::core) at: usize,
    before: Option<String>,
    pub(in crate::core) wins: HashMap<Win, Known>,
    pub look: Look,
    /// The gaps of the config file, for `gaps ... toggle`.
    own: Look,
    rules: Vec<Rule>,
    back_and_forth: bool,
    /// New windows go next to the one with the focus, instead of into half of its tile.
    pub in_rows: bool,
    opened: u64,
}

/// Numbered workspaces come first, by number.
fn order(name: &str) -> (u32, &str) {
    let digits = name.find(|c: char| !c.is_ascii_digit()).unwrap_or(name.len());
    (name[..digits].parse().unwrap_or(u32::MAX), name)
}

impl Model {
    pub fn configure(&mut self, c: &Config) {
        (self.look, self.own) = (c.look.clone(), c.look.clone());
        (self.rules, self.back_and_forth) = (c.rules.clone(), c.back_and_forth);
        self.in_rows = c.in_rows;
    }

    pub fn here(&self) -> &str {
        &self.monitors[self.at].shown
    }

    fn space(&mut self) -> &mut Space {
        let (name, at) = (self.here().to_string(), self.at);
        self.spaces.entry(name).or_insert_with(|| Space::on(at))
    }

    pub fn knows(&self, win: Win) -> bool {
        self.wins.contains_key(&win)
    }

    pub fn known(&self) -> Vec<Win> {
        self.wins.keys().copied().collect()
    }

    pub fn space_of(&self, win: Win) -> Option<&str> {
        self.wins.get(&win).map(|k| k.space.as_str())
    }

    pub fn visible(&self, win: Win) -> bool {
        let Some(name) = self.space_of(win).filter(|s| self.monitors.iter().any(|m| m.shown == *s)) else { return false };
        self.spaces.get(name).is_some_and(|s| s.floating.contains(&win) || s.tree.seen().contains(&win))
    }

    pub fn floats(&self, win: Win) -> bool {
        self.space_of(win).and_then(|s| self.spaces.get(s)).is_some_and(|s| s.floating.contains(&win))
    }

    /// The tile there, unless a floating window lies over it.
    pub fn under(&self, point: (i32, i32)) -> Option<Win> {
        let s = self.monitors.iter().find(|m| m.full.contains(point)).and_then(|m| self.spaces.get(&m.shown))?;
        let covered = s.floating.iter().any(|w| self.wins.get(w).is_some_and(|k| k.rect.contains(point)));
        self.layout(s).wins.into_iter().find(|(_, r)| !covered && r.contains(point)).map(|w| w.0)
    }

    pub fn focused_window(&self) -> Option<Win> {
        self.spaces.get(self.here())?.focused()
    }

    /// Empty workspaces exist only while they are on the screen.
    pub(in crate::core) fn prune(&mut self) {
        let shown: Vec<&String> = self.monitors.iter().map(|m| &m.shown).collect();
        self.spaces.retain(|n, s| shown.contains(&n) || !s.windows().is_empty());
    }

    pub fn add(&mut self, a: Arrival) {
        if self.knows(a.win) {
            return;
        }
        let screen = a.monitor.and_then(|id| self.monitors.iter().position(|m| m.id == id)).unwrap_or(self.at);
        let owner = self.space_of(a.owner).filter(|s| *s != SCRATCHPAD).map(str::to_string);
        let name = owner.unwrap_or_else(|| self.monitors[screen].shown.clone());
        self.opened += 1;
        let (about, nth) = (a.about.clone(), self.opened);
        self.wins.insert(a.win, Known { space: name.clone(), rect: a.rect, min: [0, 0], scratch: false, marks: vec![], about, nth });
        self.spaces.entry(name.clone()).or_insert_with(|| Space::on(screen));
        self.put(&name, a.win, a.floating);
        let run: Vec<Command> = self.rules.iter().filter(|r| r.when.fits(&a.about, &[])).flat_map(|r| r.run.clone()).collect();
        run.iter().for_each(|c| self.run_on(a.win, c));
    }

    /// Onto a workspace, with the focus of it.
    fn put(&mut self, name: &str, win: Win, floating: bool) {
        let axis = self.spaces.get(name).filter(|_| !floating && !self.in_rows).and_then(|s| self.longer(s));
        let Some(s) = self.spaces.get_mut(name) else { return };
        if axis.is_some() {
            s.tree.split(axis);
        }
        if floating { s.floating.push(win) } else { s.tree.insert(win) }
        s.lifted = floating;
    }

    /// Which way to halve the tile with the focus: along its longer side. One after the other, they wind inwards in a spiral.
    fn longer(&self, s: &Space) -> Option<Axis> {
        let on = s.tree.open_to_split()?;
        let mut all = s.clone();
        all.tree.zoom = ROOT; // its real size, however close it is
        let r = self.layout(&all).wins.into_iter().find(|w| w.0 == on)?.1;
        Some(if r.w >= r.h { Axis::Across } else { Axis::Down })
    }

    pub fn remove(&mut self, win: Win) {
        let Some(k) = self.wins.remove(&win) else { return };
        if let Some(s) = self.spaces.get_mut(&k.space) {
            s.tree.remove(win);
            s.floating.retain(|&w| w != win);
            s.lifted &= !s.floating.is_empty();
            s.full = s.full.filter(|&w| w != win);
        }
        self.prune();
    }

    /// The user went to this window by other means: a click, Alt+Tab, the map.
    pub fn focused(&mut self, win: Win) {
        let Some(name) = self.space_of(win).map(str::to_string) else { return };
        if name == SCRATCHPAD {
            return self.fetch(win);
        }
        self.show(&name);
        let s = self.space();
        s.lifted = !s.tree.focus(win);
        if s.lifted {
            s.floating.retain(|&w| w != win);
            s.floating.push(win);
        } else if s.full != Some(win) {
            s.full = None;
        }
    }

    fn show(&mut self, name: &str) {
        if name == self.here() {
            return;
        }
        let m = self.spaces.get(name).map_or(self.at, |s| s.monitor);
        self.before = Some(self.here().to_string());
        self.spaces.entry(name.to_string()).or_insert_with(|| Space::on(m));
        self.monitors[m].shown = name.to_string();
        self.at = m;
        self.prune();
    }

    fn resolve(&self, to: &Where) -> Option<String> {
        let mut names: Vec<&String> = self.spaces.keys().filter(|n| *n != SCRATCHPAD).collect();
        names.sort_by_key(|n| order(n));
        let i = names.iter().position(|n| *n == self.here())?;
        match to {
            Where::Name(n) => Some(n.clone()),
            Where::Next => names.get((i + 1) % names.len()).map(|n| n.to_string()),
            Where::Prev => names.get((i + names.len() - 1) % names.len()).map(|n| n.to_string()),
            Where::Back => self.before.clone(),
        }
    }

    fn send(&mut self, win: Win, to: &str) {
        let Some(known) = self.wins.get_mut(&win) else { return };
        if known.space == to {
            return;
        }
        let from = std::mem::replace(&mut known.space, to.to_string());
        let mut floating = false;
        if let Some(s) = self.spaces.get_mut(&from) {
            floating = !s.tree.remove(win);
            s.floating.retain(|&w| w != win);
            s.lifted &= !s.floating.is_empty();
            s.full = s.full.filter(|&w| w != win);
        }
        let at = self.at;
        self.spaces.entry(to.to_string()).or_insert_with(|| Space::on(at));
        self.put(to, win, floating);
        self.prune();
    }

    /// A window that was told to be `told` large is `is` large: learns how small it gets. False if that is not news.
    pub fn learn(&mut self, win: Win, told: [i32; 2], is: [i32; 2], slack: i32) -> bool {
        let Some(k) = self.wins.get_mut(&win) else { return false };
        let before = k.min;
        for i in 0..2 {
            // larger than told: it goes no further. Smaller than we thought it could get: then it can
            if is[i] > told[i] + slack || is[i] + slack < k.min[i] {
                k.min[i] = is[i];
            }
        }
        k.min != before
    }

    pub fn full(&self, win: Win) -> bool {
        self.space_of(win).and_then(|s| self.spaces.get(s)).is_some_and(|s| s.full == Some(win))
    }

    pub fn fullscreen(&mut self, win: Win, on: bool) {
        self.run_on(win, &Command::Fullscreen(if on { Set::On } else { Set::Off }));
    }

    /// All workspaces but the scratchpad, in order, with how many windows they hold.
    pub fn overview(&self) -> Vec<(&str, usize)> {
        let mut v: Vec<_> = self.spaces.iter().filter(|(n, _)| *n != SCRATCHPAD).map(|(n, s)| (n.as_str(), s.windows().len())).collect();
        v.sort_by_key(|v| order(v.0));
        v
    }
}

#[cfg(test)]
mod tests;
