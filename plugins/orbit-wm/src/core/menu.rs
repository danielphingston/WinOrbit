//! What the menu of a window offers.
use super::choices::Home;
use super::command::{Command, Set, Where, Zoom};
use super::config::{Config, MAIN_MODE};
use super::geom::Axis;
use super::keys;
use super::model::{DESKTOP_SPACE, Model, of_a_game};
use super::rules::About;
use super::tree::{Reshape, Shape, Tabs, Win};

#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    /// For this window, wherever the focus is.
    On(Command),
    /// Goes to the window first.
    At(Command),
    /// Has nothing to do with the window.
    Do(Command),
    /// Where its program opens from now on.
    Home(Home),
    /// Whether its program is left alone.
    Ignore(bool),
    /// A game gets a workspace to itself again.
    Own,
    /// Opens the config file.
    Edit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// Its text with the shortcut for the same, and whether it is ticked.
    Item(String, bool, Choice),
    Sub(String, Vec<Entry>),
    Title(String),
    Line,
}

struct Maker<'a> {
    model: &'a Model,
    config: &'a Config,
}

impl Maker<'_> {
    /// `like`: the command whose shortcut is shown.
    fn item(&self, text: &str, on: bool, like: Option<Command>, choice: Choice) -> Entry {
        let bind = like.and_then(|c| self.config.binds.iter().find(|b| b.mode == MAIN_MODE && b.run == [c.clone()]));
        let hint = bind.map_or(String::new(), |b| format!("\t{}", keys::name(b.mods, b.vk)));
        Entry::Item(format!("{text}{hint}"), on, choice)
    }

    /// 1 to 10, and those with other names.
    fn spaces(&self) -> Vec<String> {
        let numbers = 1..=10;
        let other = |n: &&str| !n.contains('"') && !n.parse().is_ok_and(|n: i32| numbers.contains(&n));
        let named = self.model.overview().into_iter().map(|s| s.0).filter(other).map(str::to_string);
        numbers.clone().map(|n| n.to_string()).chain(named).collect()
    }

    fn space_label(&self, n: &str) -> String {
        if self.model.desktop_1() && n == DESKTOP_SPACE {
            format!("Workspace {n} · Desktop")
        } else {
            format!("Workspace {n}")
        }
    }

    fn window(&self, win: Win) -> Vec<Entry> {
        let m = self.model;
        let space = m.space_of(win).unwrap_or_default();
        let whole = m.whole(win);
        let desktop = m.is_desktop(space);
        let to = |n: String| {
            let c = Command::MoveTo(Where::Name(n.clone()));
            self.item(&self.space_label(&n), n == space, Some(c.clone()), Choice::On(c))
        };
        let own = (whole && m.apart()).then(|| self.item("Its own workspace", of_a_game(space), None, Choice::Own));
        let mut out = vec![Entry::Sub("Move to".into(), own.into_iter().chain(self.spaces().into_iter().map(to)).collect())];
        out.push(Entry::Line);
        if !whole {
            let set = |c: fn(Set) -> Command| (Some(c(Set::Toggle)), Choice::At(c(Set::Toggle)));
            let (floats, full) = (m.floats(win), m.full(win));
            let ((k, c), (k2, c2)) = (set(Command::Floating), set(Command::Fullscreen));
            if !desktop {
                out.push(self.item("Floating", floats, k, c));
                out.push(self.item("Full screen", full, k2, c2));
            }
            if !floats && m.neighbours(win) {
                let shape = |text, s| {
                    let c = Command::Layout(Reshape::To(s));
                    self.item(text, false, Some(c.clone()), Choice::At(c))
                };
                out.push(self.item("Zoom in", false, Some(Command::Zoom(Zoom::In)), Choice::At(Command::Zoom(Zoom::In))));
                out.push(Entry::Sub("Arrange its group".into(), vec![
                    shape("Side by side", Shape::Split(Some(Axis::Across))),
                    shape("Below each other", Shape::Split(Some(Axis::Down))),
                    shape("As tabs", Shape::Tabs(Tabs::Tabbed)),
                    shape("Stacked", Shape::Tabs(Tabs::Stacked)),
                ]));
            }
        }
        out.push(self.item("Put aside (scratchpad)", false, Some(Command::Stash), Choice::On(Command::Stash)));
        out
    }

    /// What is kept for the program, for all of its windows to come.
    fn program(&self, about: &About, whole: bool) -> Vec<Entry> {
        let ignored = self.config.ignore.of(about);
        let mut out = vec![];
        if !ignored {
            let home = self.model.home(about);
            let own = whole && self.model.apart();
            let here = if own { "Its own workspace" } else if self.config.home.is_some() { "The default workspace" } else { "The workspace in use" };
            let mut at = vec![];
            if !own {
                at.push(self.item("Where it was last (remember)", home == Home::Last, None, Choice::Home(Home::Last)));
            }
            at.push(self.item(here, home == Home::Here || (own && home == Home::Last), None, Choice::Home(Home::Here)));
            at.push(Entry::Line);
            at.extend(self.spaces().into_iter().map(|n| {
                let there = Home::At(n.clone());
                self.item(&self.space_label(&n), home == there, None, Choice::Home(there))
            }));
            out.push(Entry::Sub("Always open on".into(), at));
        }
        out.push(self.item("Leave this program alone", ignored, None, Choice::Ignore(!ignored)));
        out
    }
}

/// `win`: None if it is not ours to move. `about`: None if there is no window, or its program is not known.
pub fn entries(model: &Model, config: &Config, win: Option<Win>, about: Option<&About>) -> Vec<Entry> {
    let m = Maker { model, config };
    let mut out = vec![];
    if let Some(a) = about {
        out.extend([Entry::Title(a.exe.clone()), Entry::Line]);
    }
    out.extend(win.into_iter().flat_map(|w| m.window(w)));
    if let Some(a) = about {
        out.push(Entry::Line);
        out.extend(m.program(a, win.is_some_and(|w| model.whole(w))));
    }
    if let Some(w) = win {
        out.extend([Entry::Line, m.item("Close", false, Some(Command::Kill), Choice::On(Command::Kill)), Entry::Line]);
        debug_assert!(model.knows(w));
    }
    if model.has_games() {
        let text = if model.playing() { "Leave the game" } else { "Go to the game" };
        out.push(m.item(text, false, Some(Command::Games), Choice::Do(Command::Games)));
    }
    let off = Command::Tiling(Set::Toggle);
    out.push(Entry::Sub("Tiling".into(), vec![
        m.item("Shortcuts and settings...", false, None, Choice::Edit),
        m.item("Read the settings again", false, Some(Command::Reload), Choice::Do(Command::Reload)),
        m.item("Turn tiling off", false, Some(off.clone()), Choice::Do(off)),
    ]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::DEFAULT;
    use crate::core::geom::Rect;
    use crate::core::model::Arrival;
    use crate::core::monitors::Monitor;

    /// All that can be chosen, as "submenu/text", with a * if it is ticked.
    fn flat(all: &[Entry], under: &str, out: &mut Vec<(String, Choice)>) {
        for e in all {
            match e {
                Entry::Item(t, on, c) => out.push((format!("{under}{t}{}", if *on { "*" } else { "" }), c.clone())),
                Entry::Sub(t, inner) => flat(inner, &format!("{t}/"), out),
                _ => {}
            }
        }
    }

    #[test]
    fn it_fits_the_window() {
        let conf = Config::parse(&format!("{DEFAULT}\nremember_workspace yes\nassign [exe=\"^b\"] 4"));
        let mut m = Model::default();
        m.configure(&conf);
        let full = Rect::new(0, 0, 1000, 800);
        m.set_monitors(vec![Monitor { id: 1, full, work: full, work_no_bar: None, dpi: 96, shown: String::new() }]);
        let about = |exe: &str| About { exe: exe.into(), ..About::default() };
        for (win, exe, whole) in [(1, "a.exe", false), (2, "a.exe", false), (3, "b.exe", false), (4, "game.exe", true)] {
            m.add(Arrival { win, about: about(exe), whole, ..Arrival::default() });
        }
        let menu = |win: Option<Win>, exe: Option<&str>| {
            let mut out = vec![];
            flat(&entries(&m, &conf, win, exe.map(about).as_ref()), "", &mut out);
            out
        };
        let has = |menu: &[(String, Choice)], text: &str| menu.iter().any(|e| e.0 == text);
        let a = menu(Some(1), Some("a.exe"));
        for t in ["Move to/Workspace 1\tWin+Shift+1*", "Move to/Workspace 10\tWin+Shift+0", "Floating\tWin+Shift+Space", "Zoom in\tWin+wheel up", "Always open on/Where it was last (remember)*", "Close\tWin+Shift+Q", "Leave this program alone", "Go to the game"] {
            assert!(has(&a, t), "{t}: {a:?}");
        }
        assert!(!a.iter().any(|e| e.0.contains("own workspace")));
        // alone on its workspace there is no group, and its pin is ticked
        let b = menu(Some(3), Some("b.exe"));
        assert!(has(&b, "Always open on/Workspace 4*") && !b.iter().any(|e| e.0.starts_with("Zoom") || e.0.starts_with("Arrange")));
        let g = menu(Some(4), Some("game.exe"));
        assert!(has(&g, "Move to/Its own workspace*") && has(&g, "Always open on/Its own workspace*") && !g.iter().any(|e| e.0.starts_with("Floating")));
        // the desktop
        assert_eq!(menu(None, None).len(), 4);
        // nothing is offered twice
        for m in [&a, &b, &g] {
            let mut texts: Vec<&String> = m.iter().map(|e| &e.0).collect();
            texts.sort();
            texts.dedup();
            assert_eq!(texts.len(), m.len());
        }
    }

    #[test]
    fn a_program_that_is_left_alone_can_be_taken_back() {
        let conf = Config::parse("ignore [exe=\"^a\"]");
        let mut m = Model::default();
        m.configure(&conf);
        let mut out = vec![];
        flat(&entries(&m, &conf, None, Some(&About { exe: "a.exe".into(), ..About::default() })), "", &mut out);
        assert_eq!(out[0], ("Leave this program alone*".into(), Choice::Ignore(false)));
    }
}
