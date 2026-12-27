//! On which workspace a program opens, if no rule sends it to one: where it was last, on the default one, or in sight.
use super::*;

/// How a window came to be seen.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Came {
    /// It was there before us.
    #[default]
    Before,
    /// It has just opened.
    New,
    /// It was only minimised.
    Back,
}

/// As many programs as are remembered.
const MOST: usize = 500;

impl Model {
    pub(in crate::core) fn remembers(&self, about: &About) -> bool {
        !about.exe.is_empty() && self.remember.of(about)
    }

    /// What the rules want done with a window when it opens. `assign ... current` takes back the workspaces said before.
    pub(super) fn orders(&self, about: &About) -> Vec<Command> {
        let mut run: Vec<Command> = vec![];
        for c in self.rules.iter().filter(|r| r.when.fits(about, &[])).flat_map(|r| &r.run) {
            if *c == Command::Nop {
                run.retain(|c| !matches!(c, Command::MoveTo(_)));
            } else {
                run.push(c.clone());
            }
        }
        run
    }

    /// Where a program opens, as far as that is settled before it does.
    pub(in crate::core) fn home(&self, about: &About) -> Home {
        let pin = self.orders(about).into_iter().rev().find_map(|c| if let Command::MoveTo(Where::Name(n)) = c { Some(n) } else { None });
        pin.map_or(if self.remembers(about) { Home::Last } else { Home::Here }, Home::At)
    }

    pub(super) fn home_of(&self, a: &Arrival) -> Option<String> {
        // the second window of a program opens in sight, as a new window of a browser does
        let another = || self.wins.values().any(|k| k.about.exe.eq_ignore_ascii_case(&a.about.exe));
        if a.came == Came::Back || (a.came == Came::New && another()) {
            return None;
        }
        let last = self.last.get(&a.about.exe.to_lowercase()).filter(|_| self.remembers(&a.about));
        last.or(self.home.as_ref().filter(|_| a.came == Came::New)).cloned()
    }

    /// To be called when a window has come to a workspace, and before it goes: the last one that closes counts.
    pub(super) fn note(&mut self, win: Win) {
        let Some(k) = self.wins.get(&win).filter(|k| !secret(&k.space) && self.remembers(&k.about)) else { return };
        let (exe, space) = (k.about.exe.to_lowercase(), k.space.clone());
        if self.last.len() < MOST || self.last.contains_key(&exe) {
            self.last.insert(exe, space);
        }
    }

    /// A line for each program that is remembered, to be kept until the next start.
    pub fn notes(&self) -> String {
        self.last.iter().map(|(exe, space)| format!("{exe}\t{space}\n")).collect()
    }

    pub fn read_notes(&mut self, text: &str) {
        let line = |l: &str| l.split_once('\t').filter(|(e, s)| !e.is_empty() && !s.is_empty() && !secret(s)).map(|(e, s)| (e.to_string(), s.to_string()));
        self.last = text.lines().filter_map(line).take(MOST).collect();
    }
}
