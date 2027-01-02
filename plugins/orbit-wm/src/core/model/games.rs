//! Programs that fill the screen by themselves, as games do: each has a workspace to itself. It has no number, no other window
//! opens there, and only going to the game leads to it: Alt+Tab, the map, or `games show`.
use super::*;

const GAME: &str = "__game";

/// Workspaces that have no place among the others: those of games, and the scratchpad.
pub(in crate::core) fn secret(name: &str) -> bool {
    name.starts_with("__")
}

pub fn of_a_game(name: &str) -> bool {
    name.starts_with(GAME)
}

impl Model {
    /// Whether the workspace in use is that of a game.
    pub fn playing(&self) -> bool {
        of_a_game(self.here())
    }

    pub fn has_games(&self) -> bool {
        self.wins.values().any(|k| of_a_game(&k.space))
    }

    pub(in crate::core) fn apart(&self) -> bool {
        self.apart && !self.desktop_1
    }

    /// Whether there are other tiles on its workspace.
    pub(in crate::core) fn neighbours(&self, win: Win) -> bool {
        self.space_of(win).and_then(|s| self.spaces.get(s)).is_some_and(|s| s.tree.windows().len() > 1)
    }

    /// What a workspace is called on WinOrbit's map.
    pub fn label(&self, name: &str) -> String {
        if name == SCRATCHPAD {
            return "Scratchpad".into();
        }
        if !of_a_game(name) {
            return name.into();
        }
        match self.stages().iter().position(|g| g == name) {
            Some(n) if n > 0 => format!("Game {}", n + 1),
            _ => "Game".into(),
        }
    }

    /// The workspaces of games, the oldest first.
    fn stages(&self) -> Vec<String> {
        let mut all: Vec<(u64, String)> = self.wins.values().filter(|k| of_a_game(&k.space)).map(|k| (k.nth, k.space.clone())).collect();
        all.sort();
        all.dedup_by(|a, b| a.1 == b.1);
        all.into_iter().map(|g| g.1).collect()
    }

    /// Back from a workspace like all others to one of its own.
    pub fn restage(&mut self, win: Win) {
        if !self.whole(win) || self.space_of(win).is_none_or(of_a_game) {
            return;
        }
        self.opened += 1;
        let Some(to) = self.stage(true, self.at) else { return };
        self.move_over(win, &to);
        self.focused(win);
    }

    /// A workspace for a window that has just opened, if it is to have its own.
    pub(super) fn stage(&mut self, whole: bool, screen: usize) -> Option<String> {
        if whole && self.desktop_1 {
            return Some(DESKTOP_SPACE.into());
        }
        let name = format!("{GAME}{}", self.opened);
        let under = self.ground(screen);
        (whole && self.apart).then(|| {
            self.spaces.insert(name.clone(), Space { under: Some(under), ..Space::on(screen) });
            name
        })
    }

    /// The workspace that a screen shows, or the one under the game there.
    pub(super) fn ground(&self, screen: usize) -> String {
        let shown = &self.monitors[screen].shown;
        if !of_a_game(shown) {
            return shown.clone();
        }
        let under = self.spaces.get(shown).and_then(|s| s.under.clone());
        let free = |n: &String| self.spaces.get(n).map_or(!self.monitors.iter().any(|m| m.shown == *n), |s| s.monitor == screen);
        under.filter(free).or_else(|| (1..).map(|n: i32| n.to_string()).find(free)).unwrap_or_default()
    }

    /// Away from the game in use, if there is one.
    pub(super) fn leave_game(&mut self) {
        if self.playing() {
            let to = self.ground(self.at);
            self.show(&to);
        }
    }

    /// Where a game was that is over, there is again what was there before.
    pub(super) fn clear_stages(&mut self) {
        for i in 0..self.monitors.len() {
            let shown = &self.monitors[i].shown;
            if of_a_game(shown) && self.spaces.get(shown).is_none_or(|s| s.windows().is_empty()) {
                let to = self.ground(i);
                self.spaces.entry(to.clone()).or_insert_with(|| Space::on(i));
                self.monitors[i].shown = to;
            }
        }
    }

    /// `games show`: to the game, to the next one if there are several, and back.
    pub(super) fn games(&mut self) {
        let all = self.stages();
        let next = match all.iter().position(|g| g == self.here()) {
            Some(i) => all.get(i + 1),
            None => all.first(),
        };
        match next {
            Some(to) => self.show(to),
            None => self.leave_game(),
        }
    }
}
