//! The main loop, and what it does each turn: housekeeping and drawing.
use std::collections::VecDeque;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::hangs::{BUSY, TURNS};
use super::hot_edge;
use super::switching::Switching;
use super::window::{LEAVING, QUEUE};
use super::{Dive, Host, Mode};
use crate::store;
use crate::sys::gfx::{device_lost, Gfx};
use crate::sys::windows::ThumbReq;
use crate::sys::{hook, shellkeys, taskbar, winrust};

/// How long the map is hidden before it lets go of its pictures.
const RESTED: Duration = Duration::from_secs(300);

impl Host {
    pub(super) fn main_loop(&mut self) {
        while !self.quit {
            let draw = self.mode != Mode::Hidden && (self.moving || self.dirty);
            unsafe {
                // While animating, sleep until the compositor wants the next frame; otherwise
                // until there is input or data, or the pointer is due to be looked at.
                let handles = [self.main.ready];
                let (h, ms) = if draw { (Some(&handles[..]), 100) } else { (None, self.idle_ms()) };
                let r = MsgWaitForMultipleObjectsEx(h, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                self.map.set_now(self.begun.elapsed().as_secs_f64());
                while let Some((m, w, l)) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
                    BUSY.store(m, Relaxed);
                    self.message(m, w, l);
                }
                self.tick();
                hook::answered();
                BUSY.store(1, Relaxed);
                LEAVING.store(matches!(self.mode, Mode::Leaving { .. }), Relaxed);
                let want_draw = self.mode != Mode::Hidden && (self.moving || self.dirty);
                let ready = (draw && (r == WAIT_OBJECT_0 || r == WAIT_TIMEOUT))
                    || (want_draw && WaitForSingleObject(self.main.ready, 0) == WAIT_OBJECT_0);
                if want_draw && ready {
                    self.frame();
                }
                BUSY.store(0, Relaxed);
                TURNS.fetch_add(1, Relaxed);
            }
        }
        crate::sys::tray_host::stop();
        unsafe { let _ = ShowWindow(self.hud, SW_HIDE); let _ = ShowWindow(self.hwnd, SW_HIDE); }
    }

    fn idle_ms(&self) -> u32 {
        if self.settle.is_some() || self.touch.needs_tick() {
            return 16;
        }
        if self.check_focus.is_some() || (self.switching.is_some() && !self.map.staying) {
            return 20;
        }
        let base = match self.mode {
            Mode::Hidden if self.keys_retry.is_some() => 500,
            Mode::Hidden => self.hidden_since.map_or(INFINITE, |t| RESTED.saturating_sub(t.elapsed()).as_millis() as u32 + 1),
            Mode::Docked => 2000,
            _ => self.map.next_change().map_or(500, |s| ((s * 1000.0) as u32).clamp(1, 500)),
        };
        let delay = self.map.cfg.bottom_home(self.map.barless);
        if delay > 0 && !self.map.tele.game && !matches!(self.mode, Mode::Leaving { .. }) {
            let need = self.mode != Mode::Shown || !self.map.at_home();
            if need {
                return base.min(self.hot_edge.poll_ms(Instant::now(), delay));
            }
        }
        base
    }

    /// Housekeeping that is due regardless of drawing.
    fn tick(&mut self) {
        if let Some(e) = self.save_error.take() {
            self.say(e);
            self.dirty = true;
        }
        if self.check_focus.is_some_and(|t| Instant::now() >= t) {
            self.check_focus = None;
            self.focus_moved();
        }
        if let Some((_, inward)) = self.settle.filter(|s| Instant::now() >= s.0) {
            self.settle = None;
            if self.mode == Mode::Shown {
                let at = self.map.aimed(self.mouse);
                self.map.settle_view(at, inward);
                self.moving = true;
            }
        }
        if let Some((_, tries)) = self.keys_retry.filter(|k| Instant::now() >= k.0) {
            // Right after Explorer has gone some keys can still be taken for a moment.
            self.keys_left = shellkeys::register(self.hwnd, &self.keys_left);
            self.keys_retry = (!self.keys_left.is_empty() && tries < 6)
                .then(|| (Instant::now() + Duration::from_secs(2), tries + 1));
            if self.keys_retry.is_none() && !self.keys_left.is_empty() {
                store::log(&format!("shortcuts used by other programs: {}", shellkeys::names(&self.keys_left)));
            }
        }
        if self.map.cfg.hold_to_stay && !self.map.cam.in_flight() && self.switching.as_ref().is_some_and(Switching::held) {
            self.dirty |= !self.map.staying;
            self.map.staying = true;
        }
        if self.mode == Mode::Shown && self.last_poll.elapsed().as_millis() >= 500 {
            self.refresh_windows();
        }
        // The window flown into can change where the others are, as when tiles zoom out for it. The picture lands on that.
        if matches!(self.mode, Mode::Leaving { .. }) && self.last_poll.elapsed().as_millis() >= 40 {
            let before = std::mem::replace(&mut self.dirty, false);
            self.refresh_windows();
            if self.dirty {
                self.map.world.snap();
            }
            self.dirty |= before;
        }
        if self.map.next_change() == Some(0.0) {
            self.dirty = true;
        }
        self.touch_tick();
        self.listen();
        self.free_when_resting();
        self.check_hot_edge();
        self.check_pictures();
        let live = self.mode == Mode::Shown && self.map.cfg.live_previews;
        self.awake.keep(self.map.src.windows.iter().filter(|w| live && !w.minimized).map(|w| w.hwnd));
    }

    fn check_hot_edge(&mut self) {
        let delay = self.map.cfg.bottom_home(self.map.barless);
        if delay == 0 || self.map.tele.game {
            self.hot_edge.pause();
            return;
        }
        let Some((p, mon, held)) = hot_edge::probe() else { return };
        let blocked = held
            || self.press.is_some() || self.touch.active()
            || self.switching.is_some()
            || self.map.menu.open
            || self.map.palette.open
            || matches!(self.mode, Mode::Leaving { .. });
        if self.hot_edge.update(p, mon, Instant::now(), delay, blocked) {
            // Telemetry polls fullscreen every 3 s; re-check live so a fresh game is never interrupted.
            if crate::sys::windows::full_screen_in_front() {
                self.hot_edge.pause();
                return;
            }
            match self.mode {
                Mode::Hidden | Mode::Docked => self.summon(None),
                Mode::Shown if !self.map.at_home() => self.toggle(true),
                _ => {}
            }
        }
    }

    /// Hidden for long, or while a game has the screen, the map needs no pictures. The surfaces
    /// stay, so that it still opens at once.
    fn free_when_resting(&mut self) {
        let due = |t: Instant| t.elapsed() >= RESTED || self.map.tele.game;
        if self.mode == Mode::Hidden && self.hidden_since.is_some_and(due) {
            self.hidden_since = None;
            self.thumbs.clear();
            self.map.assets.rest();
            let _ = self.g.resize(&mut self.over, 64, 64);
            self.hud_shown = None;
            self.g.trim();
        }
    }

    pub(super) fn refresh_windows(&mut self) {
        self.last_poll = Instant::now();
        let bar = winrust::running();
        let hidden_bar = bar && !winrust::bar_shown();
        self.map.tray = hidden_bar || ((taskbar::hiding() || taskbar::ws1_active()) && crate::sys::swap::explorer_running());
        self.map.barless = if bar { hidden_bar } else { taskbar::hiding() };
        let l = self.list.list(self.map.cfg.workspace1_desktop);
        self.dirty |= self.map.set_windows(l);
    }

    pub(super) fn frame(&mut self) {
        let dt = self.last_frame.elapsed().as_secs_f64();
        // The first frame after a rest must not replay the time spent idle.
        let dt = if self.moving { dt.min(0.05) } else { 1.0 / 120.0 };
        self.last_frame = Instant::now();
        self.dirty = false;
        let steered = self.pad_motion(dt);
        self.moving = self.map.step(dt) | steered;
        self.step_mode(dt);
        if self.mode == Mode::Hidden {
            return;
        }
        let begun = Instant::now();
        if let Err(e) = self.render() {
            store::log(&format!("render: {e} (device lost: {})", device_lost(&e)));
            if let Err(e) = self.rebuild_gpu() {
                store::log(&format!("cannot recover the GPU device: {e}"));
                std::process::exit(1); // the watchdog brings back a working desktop
            }
        }
        if self.map.stats.is_some() {
            let f = &mut self.map.frame_ms;
            f.push_back(begun.elapsed().as_secs_f64() * 1e3);
            if f.len() > 120 {
                f.pop_front();
            }
            let (sum, max) = f.iter().fold((0.0, 0.0f64), |a, v| (a.0 + v, a.1.max(*v)));
            self.map.stats = Some((sum / f.len() as f64, max, 1.0 / dt.max(1e-4)));
        }
    }

    fn render(&mut self) -> windows::core::Result<()> {
        let mut want = std::mem::take(&mut self.want);
        want.clear();
        let res = self.render_with(&mut want);
        self.want = want;
        res
    }

    fn render_with(&mut self, want: &mut Vec<ThumbReq>) -> windows::core::Result<()> {
        let bg = self.map.theme_now().bg;
        self.g.begin(&mut self.main, bg)?;
        self.map.draw(&mut self.g, want);
        self.g.end()?;
        self.note_pictures(want);
        let diving = match self.mode {
            Mode::Leaving { to } => to,
            _ => None,
        };
        let fading = self.soft || matches!(self.mode, Mode::Leaving { .. });
        let dive_space = if fading {
            diving.filter(|d| !d.dock).and_then(|d| self.map.world.window_space(d.hwnd))
        } else {
            None
        };
        for t in want.iter_mut().filter(|_| fading) {
            // The other windows of a workspace land together with the one that is flown into.
            let same_space = !t.dock && dive_space.is_some() && self.map.world.window_space(t.hwnd) == dive_space;
            if diving != Some(Dive { hwnd: t.hwnd, dock: t.dock }) && !same_space {
                t.alpha *= self.fade;
            }
        }
        let mut commit = self.g.set_opacity(&mut self.main, self.fade as f32)?;
        if self.mode != Mode::Docked {
            commit |= self.g.set_opacity(&mut self.over, self.fade as f32)?;
            let state = self.map.hud_state();
            if state.is_none() || state != self.hud_shown {
                self.g.begin(&mut self.over, [0.0; 4])?;
                self.map.draw_hud(&mut self.g);
                self.g.end()?;
                if self.g.present(&self.over, 0)? {
                    self.hud_shown = state;
                } else {
                    self.dirty = true;
                }
            }
        }
        if commit {
            self.g.commit()?;
        }
        // Windows shows preview changes right away, but a frame only once the GPU is done with
        // it. Handing over a finished frame together with its previews keeps the two aligned
        // at any speed; skip the GPU stall when no preview is changing.
        if self.thumbs.needs_sync(want) {
            self.g.finish()?;
        }
        if unsafe { IsWindowVisible(self.hwnd) }.as_bool() {
            self.dirty |= !self.g.present(&self.main, 1)?;
        } else {
            self.g.present_now(&self.main)?;
        }
        self.thumbs.sync(want);
        Ok(())
    }

    pub(super) fn rebuild_gpu(&mut self) -> windows::core::Result<()> {
        let (w, h) = self.main.size;
        self.map.assets.reset_gpu();
        self.map.tray_popup.reset_gpu();
        self.map.photo.reset_gpu();
        self.g = Gfx::new()?;
        self.main = self.g.surface(self.hwnd, w, h)?;
        self.over = self.g.surface(self.hud, w, h)?;
        self.hud_shown = None;
        self.dirty = true;
        Ok(())
    }
}
