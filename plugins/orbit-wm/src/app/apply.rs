//! From the model's answer to the screen.
use orbit_wm::core::arrange::Tab;
use orbit_wm::core::config::Tone;
use orbit_wm::core::model::SCRATCHPAD;
use orbit_wm::core::plan::{Placed, Plan};

use super::*;
use crate::sys::dock::Button;
use crate::sys::frames::Frame;
use crate::sys::strips::{Face, Strip};
use crate::sys::{focus, windows};

/// Windows stretches programs that know nothing of scaling, and rounds their places to whole pixels of theirs.
const SLACK: i32 = 4;

impl App {
    /// Makes the screen look as the model says. `focus`: also gives the focus to the window that should have it.
    pub(super) fn apply(&mut self, focus: bool) {
        if self.paused || self.away {
            return;
        }
        let plan = self.model.plan();
        self.mark(&plan);
        let mut moved = false;
        for p in &plan.show {
            if self.hidden.contains(&p.win) {
                if !self.cloak.show(p.win) {
                    continue; // `tick` tries again
                }
                self.hidden.remove(&p.win);
            }
            self.title(p);
            moved |= self.held.is_none_or(|h| h.0 != p.win) && self.send(p);
        }
        if focus {
            focus::give(plan.focus);
            // i3 keeps floating windows above the tiles
            let floats: Vec<Win> = plan.show.iter().filter(|p| p.floating).map(|p| p.win).collect();
            if floats.last().is_some_and(|&w| Some(w) == plan.focus) {
                floats.windows(2).rev().for_each(|w| windows::stack(w[0], w[1]));
            } else {
                floats.iter().for_each(|&w| windows::stack(w, 0));
            }
        }
        // last, so that Windows never has to find another window for the focus by itself
        self.hide(&plan);
        self.borders(&plan);
        self.spaces_on_dock();
        if moved {
            self.retries = 2;
        }
        if moved || focus {
            unsafe { SetTimer(self.window, SETTLE, 150, None) };
        }
    }

    /// True if the window had to move.
    fn send(&mut self, p: &Placed) -> bool {
        let before = self.sent.get(&p.win);
        if before == Some(&p.rect) {
            return false;
        }
        if windows::maximised(p.win) {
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
            let Some(space) = self.model.space_of(w) else { continue };
            if self.marks.get(&w).is_none_or(|s| s != space) {
                windows::mark(w, Some(if space == SCRATCHPAD { "Scratchpad" } else { space }));
                self.marks.insert(w, space.to_string());
            }
        }
    }

    fn hide(&mut self, plan: &Plan) {
        let new: Vec<Win> = plan.hide.iter().copied().filter(|w| !self.hidden.contains(w)).collect();
        if new.is_empty() {
            return;
        }
        if !restore::guarded(&mut self.guard) {
            return crate::log("nothing is hidden, as the guard could not start");
        }
        for w in new {
            self.cloak.hide(w);
            self.hidden.insert(w);
        }
    }

    /// Which tiles stay smaller than their place.
    pub(super) fn measure(&mut self, plan: &Plan) {
        let short = |p: &&Placed| !p.floating && windows::frame(p.win).is_some_and(|f| f.w < p.rect.w - SLACK || f.h < p.rect.h - SLACK);
        self.short = plan.show.iter().filter(short).map(|p| p.win).collect();
    }

    pub(super) fn borders(&mut self, plan: &Plan) {
        let held = self.held.map(|h| h.0);
        let there = |p: &&Placed| p.border.0 > 0 && !self.hidden.contains(&p.win);
        let wanted = plan.show.iter().filter(there).filter(|p| Some(p.win) != held && !windows::maximised(p.win));
        let frames: Vec<Frame> = wanted.map(|p| {
            // a floating window may have moved by itself
            let r = if p.floating || self.short.contains(&p.win) { windows::frame(p.win).unwrap_or(p.rect) } else { p.rect };
            Frame { win: p.win, rect: r.inset(-p.border.0), colour: p.border.1 }
        }).collect();
        self.frames.sync(&frames);
        self.titles(plan);
    }

    /// The strips over tabs. Also brings titles up to date that programs have changed.
    pub(super) fn titles(&mut self, plan: &Plan) {
        let strip = |s: &orbit_wm::core::arrange::Strip| {
            let face = |t: &Tab| {
                let tone = if !t.on { Tone::Behind } else if plan.focus == Some(t.win) { Tone::Focused } else { Tone::Front };
                let (back, ink) = self.model.look.title(tone);
                let more = if t.count > 1 { format!("  +{}", t.count - 1) } else { String::new() };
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
        self.dock.hide();
    }

    /// Shortly after windows were sent somewhere: sends again those that did not go, and learns which ones need more room.
    pub(super) fn settle(&mut self) {
        if self.paused || self.away || self.held.is_some() {
            return;
        }
        let plan = self.model.plan();
        let (mut late, mut news) = (vec![], false);
        for p in plan.show.iter().filter(|p| !p.floating && !windows::maximised(p.win)) {
            let Some(now) = windows::frame(p.win) else { continue };
            let there = (now.x - p.rect.x).abs() <= SLACK && (now.y - p.rect.y).abs() <= SLACK;
            let (wide, high) = (now.w > p.rect.w + SLACK, now.h > p.rect.h + SLACK);
            if there && (wide || high) && !self.model.full(p.win) {
                news |= self.model.set_min(p.win, [if wide { now.w } else { 0 }, if high { now.h } else { 0 }]);
            } else if !there {
                late.push(p.win);
            }
        }
        if !late.is_empty() && self.retries > 0 {
            let left = self.retries - 1;
            late.iter().for_each(|w| _ = self.sent.remove(w));
            self.apply(false);
            self.retries = left;
        } else if news {
            self.apply(false);
        } else {
            self.measure(&plan);
            self.borders(&plan);
        }
    }
}
