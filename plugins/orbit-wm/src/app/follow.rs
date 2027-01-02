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
            // picked on WinOrbit's map or the taskbar while the desktop shows
            Event::Front if ours && self.desk != Desk::No && self.hidden.contains(&w) => {
                self.leave_desk();
                self.model.focused(w);
                self.apply(true);
            }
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

    pub(super) fn look_soon(&mut self) {
        // not put off by further reports, or a steady stream of them would put it off for ever
        if std::mem::replace(&mut self.soon, true) {
            return;
        }
        unsafe { SetTimer(self.window, LOOK, 30, None) };
    }

    fn fronted(&mut self, w: Win) {
        let elsewhere = !self.model.visible(w);
        if elsewhere && self.just_hid.is_some_and(|(h, t)| h == w && t.elapsed() < Duration::from_millis(350)) {
            return focus::give(self.model.focused_window().filter(|&f| !self.model.desktop_only(f)));
        }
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
        self.away = self.desk_shown(&on);
        if self.away {
            // one that is minimised by itself does not make the borders of the others blink
            if self.desk == Desk::Shown {
                self.undress();
                windows::set_on_desktop(self.window as Win, Some(true));
            }
            return;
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
        self.came.retain(|&w, _| windows::exists(w));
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
        // to a game that has started, always; but not away from one (including topmost games)
        let follow = self.config.follow && !first && !self.game_in_front() && self.model.space_of(front) != Some(SCRATCHPAD);
        let along = new.iter().any(|n| n.0 == front && (follow || n.1 == Sort::Whole));
        if self.model.visible(front) || along {
            self.model.focused(front);
        }
        // not away from WinOrbit's map, a game or anything else we do not manage
        let ours = self.model.knows(front) || focus::nobody();
        self.apply(ours && (new.iter().any(|n| n.0 == front) || focused != self.model.focused_window()));
    }

    pub(super) fn sort(&self, w: Win) -> Sort {
        if self.config.ignore.any() && self.config.ignore.of(&windows::about(w)) { return Sort::No; }
        match self.sort_of(w) {
            Sort::Desktop if !self.config.desktop_workspace_1 => Sort::No,
            s => s,
        }
    }

    /// Also of windows that are to be left alone.
    pub(super) fn sort_of(&self, w: Win) -> Sort {
        let on = screens::of(w);
        let screen = self.model.monitors.iter().find(|m| m.id == on).or(self.model.monitors.first());
        screen.map_or(Sort::No, |m| windows::sort(w, m.full))
    }

    pub(super) fn fills(&self, w: Win) -> bool {
        let on = screens::of(w);
        windows::frame(w).is_none_or(|f| self.model.monitors.iter().any(|m| m.id == on && f.inset(-1).covers(&m.full)))
    }

    fn adopt(&mut self, w: Win, sort: Sort, first: bool) {
        let (whole, desktop_only) = (sort == Sort::Whole, sort == Sort::Desktop);
        let before = if desktop_only { Some(restore::untouched_admin(w)) } else if whole { Some(restore::untouched(w)) } else { restore::look(w) };
        let (Some(rect), Some(before)) = (windows::frame(w), before) else { return };
        let floating = sort == Sort::Floating || desktop_only;
        self.kept.entry(w).or_insert(before);
        let came = if first { Came::Before } else if self.met.insert(w) { Came::New } else { Came::Back };
        self.model.add(Arrival { win: w, about: windows::about(w), rect, floating, whole, desktop_only, came, owner: windows::owner(w), monitor: whole.then(|| screens::of(w)) });
        self.came.entry(w).or_insert((Instant::now(), whole)).1 |= whole;
        if desktop_only { windows::mark_admin(self.window as Win, w, true); }
        if floating || whole { self.sent.insert(w, rect); } // it stays where it opened
        if self.config.look.round.is_some() && !whole && !desktop_only && !self.model.is_desktop_win(w) {
            windows::corners(w, self.config.look.round);
        }
    }

    pub(super) fn forget(&mut self, w: Win) {
        let desktop_only = self.model.desktop_only(w);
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
        self.exposed.remove(&w);
        if desktop_only { windows::mark_admin(self.window as Win, w, false); }
        if windows::exists(w) {
            if hidden {
                self.cloak.show_now(vec![w]);
            }
            if !desktop_only { windows::mark(w, None); }
            if let Some(before) = self.kept.get(&w).filter(|_| bare) {
                windows::restyle(w, before.style, false);
            }
        }
    }

    /// Writes down where programs were last, if that has changed.
    pub(super) fn note(&mut self) {
        let now = self.model.notes();
        if now != self.noted {
            menu::save(LAST, &now);
            self.noted = now; // not again and again if that fails
        }
    }

    pub(super) fn tick(&mut self) {
        self.note();
        if self.paused || self.away || self.held.is_some() {
            return;
        }
        self.mind_games();
        if !self.game_in_front() {
            self.spaces_on_dock(); // it may have started, moved or come forward
        }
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
        if !plan.hide.is_empty() && self.sharing_in_front() != !self.exposed.is_empty() {
            self.hide(&plan);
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
        let whole = self.model.whole(w);
        if self.other_now(w, whole) {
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
}
