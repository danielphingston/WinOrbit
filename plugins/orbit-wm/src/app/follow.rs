//! Follows what the user and the programs do to the windows.

use orbit_wm::core::command::{Command, Split, Where};
use orbit_wm::core::model::{Arrival, Came, SCRATCHPAD};
use windows_sys::Win32::Foundation::POINT;

use super::*;
use crate::sys::windows::{self, Sort};
use crate::sys::{dock, focus};

impl App {
    pub(super) fn event(&mut self, what: Event, w: Win) {
        if self.paused {
            return;
        }
        let ours = self.model.knows(w);
        match what {
            Event::Front if w != focus::front() => {} // old news: the focus has moved on since
            Event::Front if ours && !self.away => self.fronted(w),
            Event::Grabbed if ours => {
                self.held = windows::frame(w).map(|r| (w, r));
                self.borders(&self.model.plan());
            }
            Event::Released => self.released(w),
            Event::Front | Event::Shown if !ours || self.away => self.look_soon(),
            Event::Gone if ours && !self.hidden.contains(&w) => self.look_soon(),
            _ => {}
        }
    }

    fn look_soon(&mut self) {
        // not put off by further reports, or a steady stream of them would put it off for ever
        if std::mem::replace(&mut self.soon, true) {
            return;
        }
        unsafe { SetTimer(self.window, LOOK, 30, None) };
    }

    fn fronted(&mut self, w: Win) {
        let elsewhere = !self.model.visible(w);
        // when a window closes, Windows picks the next one, which can be on another workspace: nobody asked to go there
        let gone = |f: Win| !windows::exists(f) || !windows::shown(f) || windows::minimised(f);
        if elsewhere && self.model.focused_window().is_some_and(gone) {
            self.look(false); // finds out and gives the focus to the next one here
            return self.apply(true);
        }
        if elsewhere && self.lost_focus.take().is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
            return focus::give(self.model.focused_window());
        }
        self.model.focused(w);
        self.apply(elsewhere);
    }

    /// A click on a title, or the wheel over them.
    pub(super) fn picked(&mut self, w: Win) {
        if !self.paused && !self.away && self.model.knows(w) {
            self.model.focused(w);
            self.apply(true);
        }
    }

    /// A click on a workspace on the dock, or the wheel over them.
    pub(super) fn space_picked(&mut self, what: usize) {
        let to = match what {
            dock::PREV => Where::Prev,
            dock::NEXT => Where::Next,
            i => match self.model.overview().get(i) {
                Some(s) if s.0 != self.model.here() => Where::Name(s.0.to_string()),
                _ => return,
            },
        };
        self.run(&[Command::Go(to)]);
    }

    fn released(&mut self, w: Win) {
        let Some((held, was)) = self.held.take() else { return };
        let Some(now) = windows::frame(held).filter(|_| held == w && self.model.knows(w)) else { return self.apply(false) };
        let mut p = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut p) };
        self.model.dropped(w, was, now, (p.x, p.y));
        self.sent.remove(&w); // back into its tile, wherever it was let go
        if self.model.floats(w) && !windows::maximised(w) {
            self.sent.insert(w, now);
        }
        self.apply(false);
    }

    /// Takes in new windows and lets go of those that are gone. `first`: at the start, or after a pause.
    pub(super) fn look(&mut self, first: bool) {
        self.soon = false;
        if self.paused {
            return;
        }
        let known = self.model.known();
        let on: Vec<Win> = known.iter().copied().filter(|w| !self.hidden.contains(w)).collect();
        // all of them hidden at once, but not by us: another virtual desktop. They stay where they are until it is over
        self.away = !on.is_empty() && on.iter().all(|&w| windows::exists(w) && windows::shown(w) && windows::cloaked(w));
        if self.away {
            return self.undress();
        }
        let focused = self.model.focused_window();
        for w in known {
            let hidden = self.hidden.contains(&w);
            let same = self.kept.get(&w).is_some_and(|b| b.pid == windows::pid(w));
            let open = windows::exists(w) && same && windows::shown(w);
            if !open || (!hidden && (windows::minimised(w) || windows::cloaked(w))) {
                self.forget(w);
            }
        }
        if focused.is_some() && focused != self.model.focused_window() {
            self.lost_focus = Some(Instant::now());
        }
        let mut new: Vec<(Win, Sort)> = windows::all().into_iter().filter(|w| !self.model.knows(*w)).map(|w| (w, self.sort(w))).collect();
        new.retain(|n| n.1 != Sort::No);
        // one that went to the tray opens anew when it comes back
        self.met.retain(|&w| windows::exists(w) && windows::shown(w));
        if first {
            self.met.extend(windows::all());
        }
        new.reverse(); // from the back, so that the one in front comes last and has the focus
        let mut tiles = 0;
        // Prune dead / recycled-PID entries before adopting new windows so recycled HWNDs keep their fresh `Before`.
        self.kept.retain(|&w, b| windows::exists(w) && windows::pid(w) == b.pid);
        for &(w, sort) in &new {
            // many at once: halves of halves, instead of one row of slivers
            if first && sort == Sort::Tile && self.model.split == Split::No {
                if tiles >= 2 {
                    self.model.run(&Command::Split(None));
                }
                tiles += 1;
            }
            self.adopt(w, sort, first);
        }
        if !new.is_empty() && !restore::write(&self.kept) {
            crate::log("the places of the windows could not be saved: tiling is off");
            return self.pause();
        }
        let front = focus::front();
        let along = self.config.follow && !first && new.iter().any(|n| n.0 == front) && self.model.space_of(front) != Some(SCRATCHPAD);
        if self.model.visible(front) || along {
            self.model.focused(front);
        }
        // not away from WinOrbit's map, a game or anything else we do not manage
        let ours = self.model.knows(front) || focus::nobody();
        self.apply(ours && (new.iter().any(|n| n.0 == front) || focused != self.model.focused_window()));
    }

    fn sort(&self, w: Win) -> Sort {
        let on = screens::of(w);
        let screen = self.model.monitors.iter().find(|m| m.id == on).or(self.model.monitors.first());
        screen.map_or(Sort::No, |m| windows::sort(w, m.full))
    }

    fn fills(&self, w: Win) -> bool {
        let on = screens::of(w);
        windows::frame(w).is_none_or(|f| self.model.monitors.iter().any(|m| m.id == on && f.inset(-1).covers(&m.full)))
    }

    fn adopt(&mut self, w: Win, sort: Sort, first: bool) {
        let whole = sort == Sort::Whole;
        let before = if whole { Some(restore::untouched(w)) } else { restore::look(w) };
        let (Some(rect), Some(before)) = (windows::frame(w), before) else { return };
        let floating = sort == Sort::Floating;
        self.kept.entry(w).or_insert(before);
        let came = if first { Came::Before } else if self.met.insert(w) { Came::New } else { Came::Back };
        self.model.add(Arrival { win: w, about: windows::about(w), rect, floating, whole, came, owner: windows::owner(w), monitor: None });
        if floating || whole {
            self.sent.insert(w, rect); // it stays where it opened
        }
        if self.config.look.round.is_some() && !whole {
            windows::corners(w, self.config.look.round);
        }
    }

    fn forget(&mut self, w: Win) {
        self.model.remove(w);
        self.sent.remove(&w);
        self.zoomed.remove(&w);
        self.seen.remove(&w);
        self.marks.remove(&w);
        self.labels.remove(&w);
        self.odd.remove(&w);
        self.uncloak_tries.remove(&w);
        self.pushed.remove(&w);
        let bare = self.bare.remove(&w);
        if self.held.is_some_and(|h| h.0 == w) {
            self.held = None;
        }
        // one that went to the tray while it was hidden must be seen when it comes back
        let hidden = self.hidden.remove(&w);
        if windows::exists(w) {
            if hidden {
                self.cloak.show_now(vec![w]);
            }
            windows::mark(w, None);
            if let Some(before) = self.kept.get(&w).filter(|_| bare) {
                windows::restyle(w, before.style, false);
            }
        }
    }

    /// Writes down where programs were last, if that has changed.
    pub(super) fn note(&mut self) {
        let now = self.model.notes();
        if now != self.noted {
            let (to, new) = (crate::folder().join(LAST), crate::folder().join("wm-last.tmp"));
            if let Err(e) = std::fs::write(&new, &now).and_then(|_| std::fs::rename(&new, &to)) {
                crate::log(&format!("{LAST} could not be written: {e}"));
            }
            self.noted = now; // not again and again if that fails
        }
    }

    pub(super) fn tick(&mut self) {
        self.note();
        if self.paused || self.away || self.held.is_some() {
            return;
        }
        self.spaces_on_dock(); // it may have started, moved or come forward
        let plan = self.model.plan();
        // Windows did not bring these back at the first try: again each time, and later on now and then, for as long as it takes
        let mut again = false;
        for p in plan.show.iter().filter(|p| self.hidden.contains(&p.win)) {
            let tries = self.uncloak_tries.entry(p.win).or_insert(0);
            *tries += 1;
            again |= *tries <= 6 || tries.is_multiple_of(10);
        }
        if again {
            return self.apply(self.model.knows(focus::front()) || focus::nobody());
        }
        self.drifted_with(&plan);
        if self.strips.any() {
            self.titles(&plan);
        }
        let w = focus::front();
        let shown_front = plan.show.iter().any(|p| p.win == w);
        if !shown_front {
            if self.hidden.contains(&w) && self.model.focused_window().is_none() {
                return focus::give(None); // what is typed must not go to a window that nobody sees
            }
            // some programs give their window its title or frame only after it was shown
            if w != 0 && !self.model.knows(w) && self.sort(w) != Sort::No {
                self.look(false);
            }
            return;
        }
        // a game that went from a window to the whole screen, or back, is another sort of window now
        // one that has come above all others while it is played is still the same
        let whole = self.model.whole(w);
        let other = if whole { !self.fills(w) } else { self.model.floats(w) && !self.model.full(w) && self.sort(w) == Sort::Whole };
        if other {
            self.forget(w);
            self.kept.remove(&w);
            return self.look(false);
        }
        let now = !whole && self.busy(w);
        if now != self.zoomed.contains(&w) {
            if now {
                self.zoomed.insert(w);
            } else {
                self.zoomed.remove(&w);
                self.sent.remove(&w);
            }
            self.apply(false);
        }
    }

    pub(super) fn screens(&mut self) {
        let now = screens::all();
        let same = |a: &Model| a.monitors.len() == now.len() && a.monitors.iter().zip(&now).all(|(a, b)| (a.id, a.full, a.work, a.dpi) == (b.id, b.full, b.work, b.dpi));
        if !same(&self.model) {
            self.model.set_monitors(now);
            self.sent.clear();
            self.apply(false);
        }
    }
}
