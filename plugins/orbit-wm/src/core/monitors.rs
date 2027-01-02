//! The screens and which workspace each of them shows.
use super::geom::{Dir, Rect};
use super::model::{DESKTOP_SPACE, Model, Seek, Space, secret};

#[derive(Debug, Clone, Default)]
pub struct Monitor {
    /// Windows' handle: the same one as long as the screen stays connected.
    pub id: isize,
    pub full: Rect,
    /// Without bars and docks.
    pub work: Rect,
    /// Work area with a hidden taskbar edge reclaimed (used on Workspaces 2+ when taskbar is only on Workspace 1).
    pub work_no_bar: Option<Rect>,
    pub dpi: i32,
    pub shown: String,
}

impl Monitor {
    /// From a length at 100 % to one on this screen.
    pub fn px(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }

    /// Work area for workspace `space`: Workspace 1 keeps Explorer's real work area (above the taskbar),
    /// while other workspaces reclaim the hidden taskbar edge when available.
    pub fn work_for(&self, space: &str) -> Rect {
        if space == DESKTOP_SPACE { self.work } else { self.work_no_bar.unwrap_or(self.work) }
    }
}

impl Model {
    /// Takes over the screens as they are now. `shown` is filled in here. Workspaces of a screen that is gone move to the first.
    pub fn set_monitors(&mut self, mut now: Vec<Monitor>) {
        if now.is_empty() {
            return; // while the PC sleeps or is locked
        }
        let place = |old: &[Monitor], i: usize| old.get(i).and_then(|m| now.iter().position(|n| n.id == m.id)).unwrap_or(0);
        for s in self.spaces.values_mut() {
            s.monitor = place(&self.monitors, s.monitor);
        }
        self.at = place(&self.monitors, self.at);
        for i in 0..now.len() {
            let kept = self.monitors.iter().find(|m| m.id == now[i].id).map(|m| m.shown.clone());
            let name = kept.or_else(|| self.spaces.iter().find(|(n, s)| s.monitor == i && !secret(n)).map(|(n, _)| n.clone()));
            let free = |n: &i32| !self.spaces.contains_key(&n.to_string());
            now[i].shown = name.unwrap_or_else(|| (1..).find(free).unwrap_or(1).to_string());
            self.spaces.entry(now[i].shown.clone()).or_insert_with(|| Space::on(i));
        }
        self.monitors = now;
        self.forget_sizes();
        self.prune();
        self.keep_in_sight(Seek::Enter);
    }

    /// The nearest screen on that side of the one in use.
    pub(super) fn screen_beside(&self, dir: Dir) -> Option<usize> {
        let (x, y) = self.monitors[self.at].full.middle();
        let far = |m: &Monitor| {
            let (mx, my) = m.full.middle();
            let (along, across) = if matches!(dir, Dir::Left | Dir::Right) { (mx - x, my - y) } else { (my - y, mx - x) };
            let along = if dir.forward() { along } else { -along };
            (along > across.abs()).then_some(along)
        };
        (0..self.monitors.len()).filter_map(|i| Some((far(&self.monitors[i])?, i))).min().map(|f| f.1)
    }
}
