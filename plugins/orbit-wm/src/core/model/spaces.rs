//! Going from one workspace to another, and sending windows there.
use super::*;

/// Numbered workspaces come first, by number.
fn order(name: &str) -> (u32, &str) {
    let digits = name.find(|c: char| !c.is_ascii_digit()).unwrap_or(name.len());
    (name[..digits].parse().unwrap_or(u32::MAX), name)
}

impl Model {
    pub(super) fn show(&mut self, name: &str) {
        if name == self.here() {
            return;
        }
        let m = self.spaces.get(name).map_or(self.at, |s| s.monitor);
        if !of_a_game(self.here()) {
            self.before = Some(self.here().to_string());
        }
        if of_a_game(name) {
            let under = self.ground(m);
            self.spaces.entry(name.to_string()).and_modify(|s| s.under = Some(under));
        }
        self.spaces.entry(name.to_string()).or_insert_with(|| Space::on(m));
        self.monitors[m].shown = name.to_string();
        self.at = m;
        self.prune();
    }

    pub(super) fn resolve(&self, to: &Where) -> Option<String> {
        let mut names: Vec<&String> = self.spaces.keys().filter(|n| !secret(n)).collect();
        names.sort_by_key(|n| order(n));
        let i = names.iter().position(|n| *n == self.here()).unwrap_or(0);
        match to {
            Where::Name(n) => Some(n.clone()),
            Where::Next | Where::Prev if self.playing() => Some(self.ground(self.at)),
            Where::Next => names.get((i + 1) % names.len()).map(|n| n.to_string()),
            Where::Prev => names.get((i + names.len() - 1) % names.len()).map(|n| n.to_string()),
            Where::Back => self.before.clone(),
        }
    }

    pub(super) fn send(&mut self, win: Win, to: &str) {
        let Some(known) = self.wins.get(&win) else { return };
        // a game keeps its workspace to itself
        if known.space != to && !of_a_game(to) {
            self.move_over(win, to);
        }
    }

    pub(super) fn move_over(&mut self, win: Win, to: &str) {
        let Some(known) = self.wins.get_mut(&win) else { return };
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
        self.note(win);
        self.put(to, win, floating);
        self.seek(to);
        self.prune();
    }

    /// All workspaces but the scratchpad and those of games, in order, with how many windows they hold.
    pub fn overview(&self) -> Vec<(&str, usize)> {
        let mut v: Vec<_> = self.spaces.iter().filter(|(n, _)| !secret(n)).map(|(n, s)| (n.as_str(), s.windows().len())).collect();
        v.sort_by_key(|v| order(v.0));
        v
    }
}
