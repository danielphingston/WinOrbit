//! The whole desktop: workspaces, their windows, and what the commands do to them.
mod commands;
mod games;
mod homes;
mod marks;
mod scratch;
mod sizes;
mod spaces;
mod view;

use std::collections::{BTreeMap, HashMap};

use super::choices::{Choices, Home};
use super::command::{Command, Set, Split, Where};
use super::config::{Config, Look};
use super::geom::Rect;
use super::monitors::Monitor;
use super::rules::{About, Criteria, Rule};
use super::tree::{Tree, Win};
pub use games::of_a_game;
pub(in crate::core) use games::secret;
pub use homes::Came;
pub use scratch::SCRATCHPAD;
pub(in crate::core) use view::Seek;

/// Workspace 1, which can optionally act as a non-tiled normal Windows desktop fallback.
pub const DESKTOP_SPACE: &str = "1";

#[derive(Debug, Clone, Default)]
pub struct Space {
    pub tree: Tree,
    /// The one with the focus last comes last.
    pub floating: Vec<Win>,
    /// The focus is with the floating windows.
    pub(in crate::core) lifted: bool,
    pub(in crate::core) full: Option<Win>,
    /// The icons of a group are selected instead of a window.
    parked: bool,
    /// It was zoomed into only to see a window that would be an icon. That ends by itself, too.
    by_itself: bool,
    pub(in crate::core) monitor: usize,
    /// For that of a game: the workspace that was there before.
    under: Option<String>,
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
    /// What was thought to be its smallest size when that was last put to the test.
    tested: [i32; 2],
    /// It belongs to the scratchpad, shown or not.
    scratch: bool,
    /// It fills the screen by itself, as a game does: it has its workspace, but nobody moves it. Among the floating ones.
    pub(in crate::core) whole: bool,
    /// Whether this window wants to float on tiled workspaces (dialogs, games, or toggled floating).
    pub(in crate::core) want_float: bool,
    /// Out-of-reach (e.g. administrator) window: pinned to Desktop Workspace 1, only cloaked/uncloaked.
    pub(in crate::core) desktop_only: bool,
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
    /// It fills the screen by itself and stays as it is.
    pub whole: bool,
    /// Out-of-reach (e.g. administrator) window pinned to Desktop Workspace 1.
    pub desktop_only: bool,
    /// The window it belongs to, as a dialog does. It opens on the same workspace.
    pub owner: Win,
    pub came: Came,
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
    home: Option<String>,
    remember: Choices,
    /// Games have workspaces to themselves.
    apart: bool,
    /// Workspace 1 stays non-tiled as a normal desktop fallback for games and orphaned windows.
    pub(in crate::core) desktop_1: bool,
    /// The workspace that each of those programs was on last.
    last: BTreeMap<String, String>,
    pub split: Split,
    opened: u64,
}

impl Model {
    pub fn configure(&mut self, c: &Config) {
        (self.look, self.own) = (c.look.clone(), c.look.clone());
        let was_d1 = self.desktop_1;
        (self.split, self.back_and_forth, self.apart, self.desktop_1) = (c.split, c.back_and_forth, !c.games_stay, c.desktop_workspace_1);
        self.choose(c);
        if self.desktop_1 && !was_d1 {
            self.release_desktop_space();
        } else if !self.desktop_1 && was_d1 {
            self.retile_desktop_space();
        }
    }

    pub fn desktop_1(&self) -> bool {
        self.desktop_1
    }

    pub fn is_desktop(&self, name: &str) -> bool {
        self.desktop_1 && name == DESKTOP_SPACE
    }

    pub fn is_desktop_win(&self, win: Win) -> bool {
        self.space_of(win).is_some_and(|s| self.is_desktop(s))
    }

    /// Only takes over where programs open.
    pub fn choose(&mut self, c: &Config) {
        (self.rules, self.home, self.remember) = (c.rules.clone(), c.home.clone(), c.remember.clone());
        self.known().into_iter().for_each(|w| self.note(w)); // those that are open already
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
        self.spaces.get(name).is_some_and(|s| s.floating.contains(&win) || self.layout(name, s).wins.iter().any(|w| w.0 == win))
    }

    pub fn floats(&self, win: Win) -> bool {
        self.space_of(win).and_then(|s| self.spaces.get(s)).is_some_and(|s| s.floating.contains(&win))
    }

    /// Whether it fills the screen by itself.
    pub fn whole(&self, win: Win) -> bool {
        self.wins.get(&win).is_some_and(|k| k.whole)
    }

    /// Whether it is an out-of-reach window pinned to Desktop Workspace 1.
    pub fn desktop_only(&self, win: Win) -> bool {
        self.wins.get(&win).is_some_and(|k| k.desktop_only)
    }

    /// Empty workspaces exist only while they are on the screen.
    pub(in crate::core) fn prune(&mut self) {
        self.clear_stages();
        let shown: Vec<&String> = self.monitors.iter().map(|m| &m.shown).collect();
        self.spaces.retain(|n, s| shown.contains(&n) || !s.windows().is_empty());
    }

    pub fn add(&mut self, a: Arrival) {
        if self.knows(a.win) {
            return;
        }
        let screen = a.monitor.and_then(|id| self.monitors.iter().position(|m| m.id == id)).unwrap_or(self.at);
        let owner = self.space_of(a.owner).filter(|s| *s != SCRATCHPAD).map(str::to_string);
        self.opened += 1;
        let desktop_only = a.desktop_only && self.desktop_1;
        let own = if desktop_only { Some(DESKTOP_SPACE.to_string()) } else { self.stage(a.whole, screen) };
        let orphan = (self.desktop_1 && a.floating && owner.is_none() && a.came != Came::Back).then(|| DESKTOP_SPACE.to_string());
        let name = own
            .or(owner)
            .or_else(|| (!desktop_only).then(|| self.home_of(&a)).flatten())
            .or(orphan)
            .unwrap_or_else(|| self.ground(screen));
        let (about, nth) = (a.about.clone(), self.opened);
        let want_float = a.floating || a.whole || desktop_only;
        self.wins.insert(a.win, Known { space: name.clone(), rect: a.rect, min: [0, 0], tested: [0, 0], scratch: false, whole: a.whole, want_float, desktop_only, marks: vec![], about, nth });
        self.spaces.entry(name.clone()).or_insert_with(|| Space::on(screen));
        self.put(&name, a.win, want_float);
        if !desktop_only {
            self.orders(&a.about).iter().for_each(|c| self.run_on(a.win, c));
            self.note(a.win);
        }
        if let Some(name) = self.space_of(a.win).map(str::to_string) {
            self.seek(&name);
        }
    }

    pub fn remove(&mut self, win: Win) {
        self.note(win);
        let Some(k) = self.wins.remove(&win) else { return };
        if let Some(s) = self.spaces.get_mut(&k.space) {
            s.tree.remove(win);
            s.floating.retain(|&w| w != win);
            s.lifted &= !s.floating.is_empty();
            s.full = s.full.filter(|&w| w != win);
            if s.by_itself {
                s.tree.zoom_off(); // there may be room again
            }
        }
        self.prune();
        // nobody asked to go into the icons
        self.keep_in_sight(Seek::Near);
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
        self.seek(&name);
    }

    pub fn full(&self, win: Win) -> bool {
        self.space_of(win).and_then(|s| self.spaces.get(s)).is_some_and(|s| s.full == Some(win))
    }

    pub fn fullscreen(&mut self, win: Win, on: bool) {
        self.run_on(win, &Command::Fullscreen(if on { Set::On } else { Set::Off }));
    }
}

#[cfg(test)]
mod tests;
