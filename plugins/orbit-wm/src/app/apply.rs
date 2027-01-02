//! From the model's answer to the screen.
use orbit_wm::core::arrange::Tab;
use orbit_wm::core::config::Tone;
use orbit_wm::core::plan::{Placed, Plan};

use super::*;
use crate::sys::dock::Button;
use crate::sys::frames::Frame;
use crate::sys::strips::{Face, Strip};
use crate::sys::{focus, windows};

impl App {
    /// Makes the screen look as the model says. `focus`: also gives the focus to the window that should have it.
    pub(super) fn apply(&mut self, focus: bool) {
        if self.paused {
            return;
        }
        if self.away {
            let on_1 = self.desk == Desk::Shown || self.model.here() == orbit_wm::core::model::DESKTOP_SPACE;
            windows::set_on_desktop(self.window as Win, Some(on_1));
            return;
        }
        // Notify WinOrbit before window moves so Explorer's taskbar hides/shows in parallel with workspace switches.
        windows::set_on_desktop(self.window as Win, Some(self.model.here() == orbit_wm::core::model::DESKTOP_SPACE));
        let plan = self.model.plan();
        self.take_off();
        self.mark(&plan);
        self.label(&plan);
        let mut moved = false;
        for p in &plan.show {
            if self.hidden.contains(&p.win) {
                // Win+D minimises those of other workspaces too
                if windows::minimised(p.win) {
                    self.desk = Desk::Rising(Instant::now());
                    self.look_soon();
                }
                if !self.cloak.show(p.win) {
                    continue; // `tick` tries again
                }
                self.hidden.remove(&p.win);
                self.exposed.remove(&p.win);
                self.uncloak_tries.remove(&p.win);
            }
            if p.whole {
                continue;
            }
            self.title(p);
            if p.free {
                continue;
            }
            moved |= self.held.is_none_or(|h| h.0 != p.win) && self.send(p);
        }
        let prev_front = focus::front();
        if focus {
            // Non-elevated orbit-wm cannot SetForegroundWindow an admin window; focus the desktop instead so
            // the previous workspace does not keep foreground focus and bounce us back when cloaked.
            focus::give(plan.focus.filter(|&w| !self.model.desktop_only(w)));
            if prev_front != 0 && focus::front() == prev_front && plan.hide.contains(&prev_front) {
                focus::give(None);
            }
            // i3 keeps floating windows above the tiles (free desktop workspaces keep native Z-order)
            let floats: Vec<Win> = plan.show.iter().filter(|p| p.floating && !p.free).map(|p| p.win).collect();
            if floats.last().is_some_and(|&w| Some(w) == plan.focus) {
                floats.windows(2).rev().for_each(|w| windows::stack(w[0], w[1]));
            } else {
                floats.iter().for_each(|&w| windows::stack(w, 0));
            }
        }
        self.raise(&plan);
        // last, so that Windows never has to find another window for the focus by itself
        self.hide(&plan);
        if prev_front != 0 && plan.hide.contains(&prev_front) {
            self.just_hid = Some((prev_front, Instant::now()));
        }
        // tiles of other workspaces too: then nothing jumps on the way there, and WinOrbit's map shows them as they will be
        for p in &plan.later {
            if self.hidden.contains(&p.win) {
                self.send(p);
            }
        }
        self.borders(&plan);
        self.spaces_on_dock();
        self.mind_games();
        if moved {
            self.retries = 2;
            self.settle_waits = 0;
        }
        if moved || focus {
            unsafe { SetTimer(self.window, SETTLE, 150, None) };
        }
    }

    /// Nothing is over the tiles: no game, no WinOrbit map, which still covers the screen while it flies into a window.
    fn in_sight(&self) -> bool {
        let front = focus::front();
        !self.game_in_front() && ((self.model.knows(front) && !self.model.whole(front)) || focus::nobody()) && !windows::map_is_open()
    }

    /// All that a window which fills the screen can bury: ours, but for those that do so themselves.
    fn small(&self) -> HashSet<Win> {
        self.model.known().into_iter().filter(|&w| !self.model.whole(w)).collect()
    }

    /// Shows the way there, if this is a zoom.
    fn take_off(&mut self) {
        let next = self.model.scene();
        let before = std::mem::replace(&mut self.scene, next);
        if let Some(flight) = before.zip(self.scene.as_ref()).and_then(|(a, b)| a.fly(b)) {
            if self.in_sight() {
                self.flights.start(flight, self.model.look.zoom_ms);
            }
        }
    }

    /// True if the window had to move.
    fn send(&mut self, p: &Placed) -> bool {
        let before = self.sent.get(&p.win);
        if before == Some(&p.rect) {
            return false;
        }
        if self.busy(p.win) {
            if before.is_some() && !self.model.full(p.win) {
                return false; // the user did that; `tick` sees when it ends
            }
            windows::unmaximise(p.win);
        }
        windows::place(p.win, p.rect);
        // or the desktop would show at the corners of the screen
        windows::corners(p.win, if self.model.full(p.win) { Some(false) } else { self.round(p.win) });
        self.sent.insert(p.win, p.rect);
        true
    }

    /// Whether the window has gone over the whole screen by itself, as browsers do for a video. It is left alone until that is over.
    pub(super) fn busy(&self, w: Win) -> bool {
        let on = || self.model.monitors.iter().find(|m| m.id == screens::of(w)).or(self.model.monitors.first());
        let alone = |full: &Rect| windows::covers(w, full) && !self.sent.get(&w).is_some_and(|s| s.covers(full));
        windows::maximised(w) || on().is_some_and(|m| alone(&m.full))
    }

    /// Brings all tiles out from behind a game, or whatever else fills the screen, along with the one that has the focus.
    fn raise(&self, plan: &Plan) {
        let front = focus::front();
        if plan.focus != Some(front) || self.model.whole(front) {
            return;
        }
        let ours = self.small();
        let mut rest: Vec<&Placed> = plan.show.iter().filter(|p| p.win != front && !p.free && !self.hidden.contains(&p.win)).collect();
        if rest.iter().any(|p| windows::buried(p.win, &ours)) {
            rest.sort_by_key(|p| !p.floating);
            rest.iter().fold(front, |above, p| {
                windows::stack(p.win, above);
                p.win
            });
            unsafe { SetTimer(self.window, SETTLE, 150, None) };
        }
    }

    /// Windows leaves the corners square once a window has no frame, unless told.
    pub(super) fn round(&self, w: Win) -> Option<bool> {
        let round = self.config.look.round;
        if self.bare.contains(&w) { round.or(Some(true)) } else { round }
    }

    /// Takes the title bar off a tile, or puts it back. Floating windows keep theirs, to be moved by.
    fn title(&mut self, p: &Placed) {
        let bare = !self.model.look.titles && !p.floating;
        if bare == self.bare.contains(&p.win) || (bare && !windows::titled(p.win)) {
            return;
        }
        let Some(before) = self.kept.get(&p.win) else { return };
        windows::restyle(p.win, before.style, bare);
        if bare { self.bare.insert(p.win) } else { self.bare.remove(&p.win) };
        self.sent.remove(&p.win); // the frame around it is another one now
    }

    fn mark(&mut self, plan: &Plan) {
        for w in plan.show.iter().map(|p| p.win).chain(plan.hide.iter().copied()) {
            if self.model.desktop_only(w) {
                continue;
            }
            let Some(space) = self.model.space_of(w).map(|s| self.model.label(s)) else { continue };
            if self.marks.get(&w) != Some(&space) {
                windows::mark(w, Some(&space));
                self.marks.insert(w, space);
            }
        }
    }

    /// For WinOrbit's map: which windows are tabs, and where their titles are.
    fn label(&mut self, plan: &Plan) {
        let now: HashMap<Win, (Rect, bool)> = plan.titles.iter().map(|t| (t.0, (t.1, t.2))).collect();
        self.labels.keys().filter(|w| !now.contains_key(w)).for_each(|&w| windows::label(w, None));
        now.iter().filter(|(w, t)| self.labels.get(w) != Some(t)).for_each(|(&w, &t)| windows::label(w, Some(t)));
        self.labels = now;
    }

    pub(super) fn hide(&mut self, plan: &Plan) {
        if self.sharing_in_front() {
            // Uncloak other-workspace windows at HWND_BOTTOM so Discord / OBS list them for screen sharing.
            // Out-of-reach (admin) windows stay cloaked because SetWindowPos(HWND_BOTTOM) fails across UIPI.
            for &w in &plan.hide {
                if self.model.desktop_only(w) {
                    if !self.hidden.contains(&w) {
                        self.cloak.hide(w);
                        self.hidden.insert(w);
                    }
                    continue;
                }
                if !self.exposed.contains(&w) {
                    windows::stack(w, HWND_BOTTOM as Win);
                    if self.cloak.show(w) {
                        windows::stack(w, HWND_BOTTOM as Win);
                        self.exposed.insert(w);
                    }
                }
                self.hidden.insert(w);
            }
            return;
        }
        let new: Vec<Win> = plan.hide.iter().copied().filter(|w| !self.hidden.contains(w) || self.exposed.contains(w)).collect();
        if new.is_empty() {
            return;
        }
        if !restore::guarded(&mut self.guard) {
            return crate::log("nothing is hidden, as the guard could not start");
        }
        for w in new {
            self.exposed.remove(&w);
            self.cloak.hide(w);
            self.hidden.insert(w);
        }
    }

    pub(super) fn borders(&mut self, plan: &Plan) {
        let held = self.held.map(|h| h.0);
        let there = |p: &&Placed| p.border.0 > 0 && !self.hidden.contains(&p.win);
        let wanted = plan.show.iter().filter(there).filter(|p| Some(p.win) != held && !self.busy(p.win));
        let frames: Vec<Frame> = wanted.map(|p| {
            // a floating window may have moved by itself
            let r = if p.floating || self.odd.contains(&p.win) { windows::frame(p.win).unwrap_or(p.rect) } else { p.rect };
            Frame { win: p.win, rect: r.inset(-p.border.0), width: p.border.0, colour: p.border.1 }
        }).collect();
        self.frames.sync(&frames);
        self.titles(plan);
        self.crowded(plan);
    }

    /// The tiles with icons, behind the others.
    fn crowded(&mut self, plan: &Plan) {
        let front = focus::front();
        let last = plan.show.iter().rev().find(|p| !p.floating && !self.hidden.contains(&p.win));
        let ours = self.small();
        // over a game only along with the other tiles
        let buried = |w: Win| plan.focus == Some(front) && !self.model.whole(front) && windows::buried(w, &ours);
        self.icons.sync(plan.icons.clone(), last.map_or(0, |p| self.frames.behind(p.win)), &buried);
    }

    /// The strips over tabs. Also brings titles up to date that programs have changed.
    pub(super) fn titles(&mut self, plan: &Plan) {
        let strip = |s: &orbit_wm::core::arrange::Strip| {
            let face = |t: &Tab| {
                let tone = if !t.on { Tone::Behind } else if plan.focus == Some(t.win) { Tone::Focused } else { Tone::Front };
                let (back, ink) = self.model.look.title(tone);
                let more = if t.all.len() > 1 { format!("  +{}", t.all.len() - 1) } else { String::new() };
                // as in i3, those that begin with _ are not shown
                let marks = self.model.marks(t.win).iter().filter(|m| self.model.look.marks && !m.starts_with('_'));
                let marks: String = marks.map(|m| format!("[{m}] ")).collect();
                Face { win: t.win, text: marks + &windows::title(t.win) + &more, rect: t.rect, on: t.on, back, ink }
            };
            Strip { rect: s.rect, faces: s.tabs.iter().map(face).collect() }
        };
        let all = plan.strips.iter().map(strip).collect();
        self.strips.sync(all, &|w| self.frames.behind(w));
    }

    /// The workspaces on PowerToys' dock, and like i3 the mode that the keys are in, if it is another one.
    pub(super) fn spaces_on_dock(&mut self) {
        let here = self.model.here();
        let spaces = self.model.overview().into_iter().map(|(name, _)| {
            Button { text: name.to_string(), tone: if name == here { Tone::Focused } else { Tone::Behind } }
        });
        let mode = (self.mode != MAIN_MODE).then(|| Button { text: self.mode.clone(), tone: Tone::Front });
        self.dock.sync(spaces.chain(mode).collect(), &self.model.look);
    }

    /// Takes borders, titles and workspaces off the screen.
    pub(super) fn undress(&mut self) {
        self.frames.sync(&[]);
        self.strips.sync(vec![], &|w| w);
        self.icons.sync(vec![], 0, &|_| false);
        self.scene = None;
        self.dock.hide();
    }
}
