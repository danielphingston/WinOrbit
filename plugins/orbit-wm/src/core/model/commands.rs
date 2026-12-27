//! What the commands and the mouse do to the model.
use super::*;
use crate::core::command::{Adjust, Zoom};
use crate::core::geom::Dir;
use crate::core::tree::Amount;

impl Model {
    /// What a rule or a shortcut does to one window.
    pub fn run_on(&mut self, win: Win, c: &Command) {
        match (c, self.space_of(win) == Some(SCRATCHPAD)) {
            (Command::Stash, _) => return self.stash(win),
            (Command::Scratchpad, _) => return self.scratchpad_of(win),
            (Command::FocusIt, _) => return self.focused(win),
            (Command::Mark { name, add, toggle }, _) => return self.mark(win, name, *add, *toggle),
            (Command::Unmark(name), _) => return self.unmark(Some(win), name.as_deref()),
            (Command::MoveToMark(name), _) => return self.send_to_mark(win, name),
            (Command::SwapWithMark(name), _) => return self.swap_with_mark(win, name),
            (Command::Floating(set), true) if !set.of(true) => self.fetch(win),
            (Command::Fullscreen(_), true) => return,
            (Command::Fullscreen(_) | Command::Floating(_), _) if self.whole(win) => return,
            _ => {}
        }
        let Some(name) = self.space_of(win).map(str::to_string) else { return };
        let Some(s) = self.spaces.get_mut(&name) else { return };
        match c {
            Command::Floating(set) => {
                let was = s.floating.contains(&win);
                match (was, set.of(was)) {
                    (false, true) => {
                        s.tree.remove(win);
                        s.floating.push(win);
                        s.lifted = true;
                        let work = self.monitors[s.monitor].work;
                        if let Some(k) = self.wins.get_mut(&win) {
                            let most = Rect::new(0, 0, k.rect.w.min(work.w * 4 / 5), k.rect.h.min(work.h * 4 / 5));
                            k.rect = most.centred_in(&work);
                        }
                    }
                    (true, false) => {
                        s.floating.retain(|&w| w != win);
                        self.put(&name, win, false);
                        if let Some(k) = self.wins.get_mut(&win) {
                            k.scratch = false;
                        }
                    }
                    _ => {}
                }
            }
            Command::Fullscreen(set) => s.full = set.of(s.full == Some(win)).then_some(win),
            Command::MoveTo(to) => {
                if let Some(to) = self.resolve(to) {
                    self.send(win, &to);
                }
            }
            _ => {}
        }
    }

    /// `run`, before it is seen to that the focus stays in sight.
    pub(super) fn act(&mut self, c: &Command) -> bool {
        let win = self.focused_window();
        let lifted = win.is_some_and(|w| self.floats(w));
        match c {
            Command::Focus(dir) if lifted && !self.space().tree.is_empty() => {
                let _ = dir; // from a floating window back to the tiles
                self.space().lifted = false;
            }
            Command::Focus(dir) => {
                if self.space().tree.focus_dir(*dir) {
                    self.space().full = None;
                } else if let Some(m) = self.screen_beside(*dir) {
                    self.at = m;
                }
            }
            Command::FocusParent => self.space().tree.focus_parent(),
            Command::FocusChild => self.space().tree.focus_child(),
            Command::FocusMode => {
                let s = self.space();
                s.lifted = !lifted && !s.floating.is_empty();
            }
            Command::Move(..) | Command::Resize { .. } if win.is_some_and(|w| self.whole(w)) => {}
            Command::Move(dir, px) => match win.filter(|_| lifted) {
                Some(w) => self.nudge(w, *dir, *px),
                None => {
                    if !self.space().tree.move_dir(*dir) {
                        if let (Some(m), Some(w)) = (self.screen_beside(*dir), win) {
                            let to = self.monitors[m].shown.clone();
                            self.send(w, &to);
                            self.focused(w);
                        }
                    }
                }
            },
            Command::MoveTo(to) => {
                let Some(to) = self.resolve(to) else { return true };
                let wins = if lifted { win.into_iter().collect() } else { self.space().tree.selected() };
                wins.into_iter().for_each(|w| self.send(w, &to));
            }
            Command::Stash => {
                let wins = if lifted { win.into_iter().collect() } else { self.space().tree.selected() };
                wins.into_iter().for_each(|w| self.stash(w));
            }
            Command::Scratchpad => self.scratchpad(),
            Command::Unmark(name) => self.unmark(None, name.as_deref()),
            Command::On(when, run) => {
                for w in self.chosen(when) {
                    run.iter().for_each(|c| self.run_on(w, c));
                }
            }
            Command::Go(to) => {
                let back = self.back_and_forth && matches!(to, Where::Name(n) if n == self.here());
                if let Some(name) = self.resolve(if back { &Where::Back } else { to }) {
                    self.show(&name);
                }
            }
            Command::Split(axis) => self.space().tree.choose(*axis),
            Command::Layout(how) => self.space().tree.layout(how),
            Command::Resize { dir, either, px, by } => {
                if let Some(w) = win {
                    self.resize(w, lifted, *dir, *either, *px, *by);
                }
            }
            Command::Gaps { outer, how, px } => {
                let own = if *outer { self.own.outer } else { self.own.inner };
                let v = if *outer { &mut self.look.outer } else { &mut self.look.inner };
                *v = match how {
                    Adjust::Set => *px,
                    Adjust::Plus => v.saturating_add(*px),
                    Adjust::Minus => v.saturating_sub(*px),
                    Adjust::Toggle if *v == 0 => if own > 0 { own } else { *px },
                    Adjust::Toggle => 0,
                }
                .clamp(0, 200);
            }
            Command::Zoom(how) => {
                let s = self.space();
                s.lifted &= s.tree.is_empty();
                match how {
                    _ if s.full.is_some() => s.full = s.full.filter(|_| *how == Zoom::In),
                    Zoom::In => _ = s.tree.zoom_in(),
                    Zoom::Out => _ = s.tree.zoom_out(),
                    Zoom::Off => s.tree.zoom_off(),
                }
            }
            Command::Titles(set) => self.look.titles = set.of(self.look.titles),
            Command::Floating(_) | Command::Fullscreen(_) | Command::Mark { .. } | Command::MoveToMark(_) | Command::SwapWithMark(_) => {
                if let Some(w) = win {
                    self.run_on(w, c);
                }
            }
            _ => return false,
        }
        true
    }

    fn nudge(&mut self, win: Win, dir: Dir, px: i32) {
        if let Some(k) = self.wins.get_mut(&win) {
            let by = if dir.forward() { px } else { px.saturating_neg() };
            if matches!(dir, Dir::Left | Dir::Right) {
                k.rect.x = k.rect.x.saturating_add(by);
            } else {
                k.rect.y = k.rect.y.saturating_add(by);
            }
        }
    }

    fn resize(&mut self, win: Win, lifted: bool, dir: Dir, either: bool, px: i32, by: Amount) {
        if lifted {
            if let Some(k) = self.wins.get_mut(&win) {
                let across = matches!(dir, Dir::Left | Dir::Right);
                let len = if across { &mut k.rect.w } else { &mut k.rect.h };
                let new = len.saturating_add(px).clamp(80, 16_384);
                let grown = new - *len;
                *len = new;
                if !dir.forward() {
                    if across {
                        k.rect.x = k.rect.x.saturating_sub(grown);
                    } else {
                        k.rect.y = k.rect.y.saturating_sub(grown);
                    }
                }
            }
            return;
        }
        let Some(now) = self.spaces.get(self.here()).map(|s| self.layout(s)) else { return };
        let tree = &mut self.space().tree;
        if !tree.resize(win, dir, by, &now) && either {
            tree.resize(win, dir.back(), by, &now);
        }
    }

    /// The end of a drag with the mouse, from `was` to `now` (visible frames). A moved tile trades places with the one under
    /// the pointer, a resized one takes the edges it touches with it.
    pub fn dropped(&mut self, win: Win, was: Rect, now: Rect, pointer: (i32, i32)) {
        let Some(name) = self.space_of(win).map(str::to_string) else { return };
        if self.floats(win) {
            if let Some(k) = self.wins.get_mut(&win) {
                k.rect = now;
            }
            return;
        }
        let Some(layout) = self.spaces.get(&name).map(|s| self.layout(s)) else { return };
        if (was.w, was.h) != (now.w, now.h) {
            if let Some(s) = self.spaces.get_mut(&name) {
                for (dir, px) in now.grown_since(&was).into_iter().filter(|g| g.1 != 0) {
                    s.tree.resize(win, dir, Amount::Pixels(px), &layout);
                }
            }
            return;
        }
        if let Some(&(other, _)) = layout.wins.iter().find(|(w, r)| *w != win && r.contains(pointer)) {
            if let Some(s) = self.spaces.get_mut(&name) {
                s.tree.swap(win, other);
            }
        } else if let Some(m) = self.monitors.iter().position(|m| m.full.contains(pointer)) {
            let to = self.monitors[m].shown.clone();
            self.send(win, &to);
        }
    }
}
