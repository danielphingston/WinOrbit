//! What the shortcuts do, beyond moving windows around.
use orbit_wm::core::command::{Command, Where, Zoom};
use orbit_wm::core::config::Bind;
use orbit_wm::core::keys;
use windows_sys::Win32::Foundation::POINT;

use super::*;
use crate::sys::hook::Key;
use crate::sys::{focus, windows};

/// Whether holding the key down should go on and on.
fn repeats(b: &Bind) -> bool {
    use Command::*;
    b.run.iter().all(|c| matches!(c, Focus(_) | Move(..) | Resize { .. } | Gaps { .. } | Go(Where::Next | Where::Prev)))
}

/// Whether it is about the windows on the screen, and not about us or other programs.
fn needs_windows(c: &Command) -> bool {
    use Command::*;
    !matches!(c, Exec(_) | Reload | Exit | Mode(_) | Tiling(_) | Nop)
}

impl App {
    pub(super) fn key(&mut self, id: usize) {
        if let Some((vk, run)) = self.config.binds.get(id).map(|b| (b.vk, b.run.clone())) {
            // the wheel zooms where the pointer is, as on WinOrbit's map
            if keys::wheel(vk) && run.contains(&Command::Zoom(Zoom::In)) && !self.paused {
                let mut p = POINT { x: 0, y: 0 };
                unsafe { GetCursorPos(&mut p) };
                self.model.aim((p.x, p.y));
            }
            self.run(&run);
        }
    }

    pub(super) fn run(&mut self, commands: &[Command]) {
        let mut changed = false;
        if !self.paused && commands.iter().any(needs_windows) {
            self.leave_desk();
        }
        for c in commands {
            match c {
                Command::Kill => {
                    // never one behind the window the user is looking at
                    if let Some(w) = self.model.focused_window().filter(|&w| w == focus::front()) {
                        windows::close(w);
                    }
                }
                Command::On(when, run) if !self.paused && !self.away => {
                    if when.title.is_some() {
                        for w in self.model.known() {
                            self.model.retitle(w, windows::title(w));
                        }
                    }
                    if run.contains(&Command::Kill) {
                        self.model.chosen(when).into_iter().for_each(windows::close);
                    }
                    changed |= self.model.run(c);
                }
                Command::Exec(line) => shell::start(line),
                Command::Reload => self.configure(crate::read_config(), false),
                Command::Exit => _ = unsafe { PostMessageW(self.window, WM_CLOSE, 0, 0) },
                Command::Mode(m) => {
                    self.mode = m.clone();
                    self.set_keys();
                    if !self.paused && !self.away {
                        self.spaces_on_dock();
                    }
                }
                Command::Tiling(set) => match (self.paused, set.of(!self.paused)) {
                    (false, false) => self.pause(),
                    (true, true) => self.resume(),
                    _ => {}
                },
                _ if self.paused || self.away => {}
                Command::Menu => _ = unsafe { PostMessageW(self.window, WM_MENU, 0, 0) },
                c => changed |= self.model.run(c),
            }
        }
        if changed {
            self.apply(true);
        }
    }

    pub(super) fn configure(&mut self, config: Config, start: bool) {
        for (line, what) in &config.problems {
            crate::log(&format!("orbitwm.conf, line {line}: {what}"));
        }
        self.model.configure(&config);
        config.start.iter().filter(|s| start || s.always).for_each(|s| shell::start(&s.line));
        if config.look.round != self.config.look.round {
            self.frames.round(config.look.round);
            self.strips.round(config.look.round);
            self.icons.round(config.look.round);
            self.sent.clear(); // sent again, with their new corners
        }
        if config.desktop_workspace_1 != self.config.desktop_workspace_1 {
            self.sent.clear();
        }
        self.config = config;
        self.mode = MAIN_MODE.into();
        self.set_keys();
        if !start {
            self.drop_ignored();
            self.look_soon(); // others may no longer be left alone
            self.apply(false);
        }
    }

    pub(super) fn set_keys(&self) {
        // during a pause only what ends it
        let kept = |b: &Bind| if self.paused { b.run.iter().any(|c| matches!(c, Command::Tiling(_) | Command::Exit)) } else { !self.for_the_game(b) };
        let mode = if self.paused { MAIN_MODE } else { &self.mode };
        let binds = self.config.binds.iter().enumerate().filter(|(_, b)| b.mode == mode && kept(b));
        let keys = binds.map(|(id, b)| Key { mods: b.mods, vk: b.vk, id, repeats: repeats(b) }).collect();
        hook::set(self.window, keys);
    }

    /// Gives all windows back. Which workspace each is on is kept, for after a pause.
    fn release(&mut self) {
        self.undress();
        for w in self.model.known() {
            if self.model.desktop_only(w) {
                windows::mark_admin(self.window as Win, w, false);
            }
        }
        windows::set_on_desktop(self.window as Win, None);
        restore::give_back(&self.kept, &mut self.cloak);
        self.hidden.clear();
        self.exposed.clear();
        self.sent.clear();
        self.seen.clear();
        self.odd.clear();
        self.marks.clear();
        self.labels.clear();
        self.pushed.clear();
        self.bare.clear();
        self.zoomed.clear();
        self.uncloak_tries.clear();
        self.settle_waits = 0;
        self.held = None;
        self.desk = Desk::No;
    }

    pub(super) fn pause(&mut self) {
        self.paused = true;
        self.release();
        self.set_keys();
    }

    /// Everything back to its workspace, as far as it is still there.
    fn resume(&mut self) {
        self.paused = false;
        self.set_keys();
        for (&w, b) in self.kept.iter_mut().filter(|(w, b)| windows::exists(**w) && windows::pid(**w) == b.pid) {
            if b.is_untouched() || self.model.desktop_only(w) || self.model.whole(w) {
                continue;
            }
            // it may have been moved in the meantime
            if let Some(now) = restore::look(w) {
                *b = now;
            }
            if self.config.look.round.is_some() && !self.model.is_desktop_win(w) {
                windows::corners(w, self.config.look.round);
            }
        }
        for w in self.model.known() {
            if self.model.desktop_only(w) {
                windows::mark_admin(self.window as Win, w, true);
            }
        }
        if !restore::write(&self.kept) {
            crate::log("the places of the windows could not be saved: tiling is off");
            return self.pause();
        }
        self.look(self.model.known().is_empty());
    }

    pub(super) fn end(&mut self) {
        self.note();
        if !self.paused {
            self.pause();
        }
        hook::set(self.window, vec![]);
    }
}
