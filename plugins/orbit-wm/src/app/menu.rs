//! The menu of a window: what is under the pointer, and what is done with the choice.
use std::cell::Cell;

use orbit_wm::core::choices::{with_home, with_ignore};
use orbit_wm::core::command::{Command, Where};
use orbit_wm::core::menu::{Choice, Entry, entries};
use orbit_wm::core::rules::About;

use super::*;
use crate::sys::popup::{self, WM_MENU};
use crate::sys::windows::{self, Sort};
use crate::sys::focus;

/// What was chosen for programs in the menu. The user's own file is left as it is.
pub const CHOSEN: &str = "orbitwm-menu.conf";

/// Writes one of our files, whole or not at all.
pub(super) fn save(name: &str, text: &str) -> bool {
    let to = crate::folder().join(name);
    let new = to.with_extension("tmp");
    let done = std::fs::write(&new, text).and_then(|_| std::fs::rename(&new, &to));
    if let Err(e) = &done {
        crate::log(&format!("{name} could not be written: {e}"));
    }
    done.is_ok()
}

struct Under {
    /// If it is one of ours to move.
    win: Option<Win>,
    about: Option<About>,
}

/// Not from within the app: the menu waits for the user, and the windows go on meanwhile.
pub(super) fn open(window: HWND) {
    thread_local!(static OPEN: Cell<bool> = const { Cell::new(false) });
    if OPEN.replace(true) {
        // another click somewhere else: there instead
        unsafe {
            EndMenu();
            PostMessageW(window, WM_MENU, 0, 0);
        }
        return;
    }
    if let Some((under, all)) = with(|a| a.offer()).flatten() {
        let front = focus::front();
        let choice = popup::show(window, &all);
        // it was ours for the menu, unless the user has gone on to something else
        if focus::front() == window as Win || focus::nobody() {
            focus::give(Some(front).filter(|&w| windows::exists(w)));
        }
        if let Some(c) = choice {
            with(|a| a.chosen(under, c));
        }
    }
    OPEN.set(false);
}

impl App {
    fn offer(&self) -> Option<(Under, Vec<Entry>)> {
        if self.paused || self.away || windows::map_is_open() {
            return None;
        }
        let w = windows::under_pointer();
        // our titles, borders and icons are windows, too
        let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut p) };
        let placed = || self.model.plan().show.iter().find(|s| s.rect.contains((p.x, p.y))).map(|s| s.win);
        let win = if windows::pid(w) == std::process::id() { placed() } else { Some(w) };
        let win = win.map(|w| if self.model.knows(w) { w } else { windows::first_owner(w) });
        let about = win.map(windows::about).filter(|a| !a.exe.is_empty());
        let ours = win.filter(|&w| self.model.knows(w));
        // what we do not tile anyway has no use for a menu about that
        let about = about.filter(|a| ours.is_some() || (self.config.ignore.of(a) && win.is_some_and(|w| self.sort_of(w) != Sort::No)));
        let all = entries(&self.model, &self.config, ours, about.as_ref());
        Some((Under { win: ours, about }, all))
    }

    fn chosen(&mut self, under: Under, choice: Choice) {
        // it may be gone by now
        let win = under.win.filter(|&w| self.model.knows(w) && windows::exists(w));
        match (choice, win, under.about) {
            (Choice::On(Command::Kill), Some(w), _) => windows::close(w),
            (Choice::On(c), Some(w), _) => {
                self.model.apply_to(w, &c);
                self.apply(true);
            }
            (Choice::At(c), Some(w), _) => {
                self.model.focused(w);
                self.run(&[c]);
                self.apply(true);
            }
            (Choice::Own, Some(w), _) => {
                self.model.restage(w);
                self.apply(true);
            }
            (Choice::Do(c), ..) => self.run(&[c]),
            (Choice::Edit, ..) => {
                let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
                shell::start(&format!("\"{windir}\\System32\\notepad.exe\" \"{}\"", crate::folder().join("orbitwm.conf").display()));
            }
            (Choice::Home(home), w, Some(a)) => {
                self.choose(&|t| with_home(t, &a.exe, &home));
                // it belongs there now
                if let (Some(w), orbit_wm::core::choices::Home::At(n)) = (w, home) {
                    self.model.apply_to(w, &Command::MoveTo(Where::Name(n)));
                    self.apply(true);
                }
            }
            (Choice::Ignore(on), _, Some(a)) => {
                self.choose(&|t| with_ignore(t, &a.exe, on));
                self.drop_ignored();
                self.look(false);
                self.apply(true);
            }
            _ => {}
        }
    }

    /// Changes the file with the choices, and does as it says from now on.
    fn choose(&mut self, change: &dyn Fn(&str) -> String) {
        let old = std::fs::read_to_string(crate::folder().join(CHOSEN)).unwrap_or_default();
        if !save(CHOSEN, &change(&old)) {
            return;
        }
        // only this: the user may be in the middle of changing the rest
        let now = crate::read_config();
        self.model.choose(&now);
        (self.config.rules, self.config.home, self.config.remember, self.config.ignore) = (now.rules, now.home, now.remember, now.ignore);
    }

    /// Lets go of the windows of programs that are to be left alone (and admin windows when Desktop Workspace 1 turns off).
    pub(super) fn drop_ignored(&mut self) {
        let drop_admin = !self.config.desktop_workspace_1;
        let check_ignore = self.config.ignore.any();
        if !check_ignore && !drop_admin {
            return;
        }
        let known = self.model.known().into_iter();
        let dropped: Vec<(Win, bool)> = known
            .filter_map(|w| {
                let admin = self.model.desktop_only(w);
                ((drop_admin && admin) || (check_ignore && self.config.ignore.of(&windows::about(w)))).then_some((w, admin))
            })
            .collect();
        for (w, admin) in dropped {
            self.forget(w);
            if !admin {
                windows::corners(w, None);
            }
            self.kept.remove(&w);
        }
    }
}
