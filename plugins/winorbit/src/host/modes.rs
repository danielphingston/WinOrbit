//! Going from one mode to another: opening the map, covering the monitor and leaving again.
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use orbit_core::{smooth, AltTabStyle, R, V2};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{Dive, Host, Mode};
use crate::store;
use crate::sys::settings;
use crate::sys::windows as wins;
use crate::ui::world::{preview_rect, Thing, WINDOWS};

/// Apps and games are looked for again when the map opens, but not more often than this.
const SCAN_AGAIN: Duration = Duration::from_secs(600);

impl Host {
    pub(super) fn step_mode(&mut self, dt: f64) {
        match self.mode {
            Mode::Shown | Mode::Docked => {
                if self.fade < 1.0 {
                    self.fade = (self.fade + dt / 0.13).min(1.0);
                    self.moving = true;
                }
            }
            Mode::Leaving { to } => {
                self.moving = true;
                self.fade = if to.is_some() {
                    1.0 - smooth(0.6, 1.0, self.map.cam.progress())
                } else {
                    (self.fade - dt / 0.14).max(0.0)
                };
                if self.fade <= 0.0 || (to.is_some() && !self.map.cam.in_flight()) {
                    self.left();
                }
            }
            Mode::Hidden => {}
        }
    }

    /// Opens the map. `step` starts an Alt+Tab session.
    ///
    /// The first frame shows the current window's preview exactly where the window is, so
    /// opening the map looks like the camera pulling back from the app itself.
    pub(super) fn summon(&mut self, step: Option<i32>) {
        let was = self.mode;
        let front = unsafe { GetForegroundWindow() };
        if was != Mode::Shown {
            self.cover_monitor(front);
            self.refresh_windows();
            if was == Mode::Hidden {
                self.map.world.snap();
            }
            let front = front.0 as isize;
            self.came_from = self.map.world.window_preview(front).map(|_| front);
            self.map.fake_thumbs = false;
            self.map.hover = None;
            let small = self.goes_instantly(front);
            let style = step.map(|_| if small { AltTabStyle::Instant } else { self.map.cfg.alt_tab_style }).filter(|s| *s != AltTabStyle::Fly);
            let windows = Thing::Cluster(WINDOWS.into());
            if let Some((c, lz)) = style.and_then(|_| Some(self.map.framing_of(&windows, self.map.world.rect_of(&windows)?))) {
                // Appears in place. A fade settles forward by a few percent, nothing more.
                let fade = style == Some(AltTabStyle::Fade);
                self.soft = fade;
                self.fade = if fade { 0.0 } else { 1.0 };
                self.map.cam.jump((c, if fade { lz - 0.04 } else { lz }));
            } else if small {
                self.soft = false;
                self.fade = 1.0;
                self.jump_home();
            } else if !matches!(was, Mode::Leaving { .. }) {
                self.soft = false;
                match self.window_camera(front, step.is_none() && self.from_pin == Some(front)) {
                    Some((c, _)) => self.map.cam.jump(c),
                    None => self.jump_home(),
                }
                self.fade = 0.0;
            }
            self.mode = Mode::Shown;
            self.hidden_since = None;
            self.visible.store(true, Relaxed);
            self.sampler.unpark();
            self.look_around();
            self.look_at_wallpaper();
            self.map.tick_clock();
            self.dirty = true;
            self.last_frame = Instant::now();
            self.frame(); // so the first visible frame is current
            self.raise();
        }
        match step {
            Some(d) => self.start_switching(d),
            None => self.map.cam.fly_home(),
        }
        self.moving = true;
    }

    /// What may have changed while the map was hidden.
    fn look_around(&mut self) {
        let still = !settings::animations_on();
        if std::mem::replace(&mut self.map.still, still) != still {
            self.map.resync();
        }
        // Right after sign-in Windows may not have had a list of apps yet.
        if self.scanned.elapsed() > SCAN_AGAIN || self.map.src.apps.is_empty() {
            self.scanned = Instant::now();
            self.map.look_for_new();
        } else {
            self.map.refresh_recents();
        }
    }

    pub(super) fn raise(&self) {
        let r = self.mon;
        unsafe {
            for h in [self.hwnd, self.hud] {
                let _ = SetWindowPos(
                    h,
                    HWND_TOPMOST,
                    r.x as i32,
                    r.y as i32,
                    r.w as i32,
                    r.h as i32,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        wins::to_front(self.hwnd);
    }

    /// Sizes everything to the full bounds of the monitor the user is working on.
    pub(super) fn cover_monitor(&mut self, front: HWND) {
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let (r, _) = if front.is_invalid() || front == self.hwnd {
                wins::monitor_at(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY))
            } else {
                wins::monitor_rects(front)
            };
            if r == self.mon {
                let (w, h) = self.main.size;
                if self.over.size != (w, h) {
                    let _ = self.g.resize(&mut self.over, w, h);
                    self.hud_shown = None;
                }
                return;
            }
            if r.w < 1.0 {
                return;
            }
            self.mon = r;
            for h in [self.hwnd, self.hud] {
                let _ = SetWindowPos(h, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOACTIVATE | SWP_NOZORDER);
            }
            let s = GetDpiForWindow(self.hwnd).max(96) as f64 / 96.0;
            let (w, h) = (r.w as u32, r.h as u32);
            let resized = self.g.resize(&mut self.main, w, h).and_then(|_| self.g.resize(&mut self.over, w, h));
            if let Err(e) = resized {
                store::log(&format!("resize: {e}"));
                self.main.size = (w, h);
                let _ = self.rebuild_gpu();
            }
            self.map.resize(w, h, s);
        }
    }

    fn jump_home(&mut self) {
        self.map.cam.jump(self.map.cam.home());
    }

    /// Whether the camera leaves out the flight to or from this window: small ones would shrink
    /// and grow the whole screen for little to see.
    fn goes_instantly(&self, hwnd: isize) -> bool {
        let win = self.map.world.window_preview(hwnd).filter(|_| self.map.cfg.small_instant);
        win.is_some_and(|(_, w)| w.space.is_none() && is_small(&w.rect, &self.mon))
    }

    /// Camera for which a window's preview covers the window itself. With `dock`, the preview
    /// beside home is used if the window has one.
    fn window_camera(&self, hwnd: isize, dock: bool) -> Option<((V2, f64), Dive)> {
        let world = &self.map.world;
        let beside = world.dock_of(hwnd).filter(|_| dock).map(|(i, w)| (preview_rect(i.goal, &i.spec.thing, w), w));
        let dive = Dive { hwnd, dock: beside.is_some() };
        let (world, win) = beside.or_else(|| world.window_preview(hwnd))?;
        let r = if dive.dock { win.rect } else { win.seen() };
        let local = R::new(r.x - self.mon.x, r.y - self.mon.y, r.w, r.h);
        (!win.minimized && local.intersects(&self.map.vp)).then(|| (self.map.cam.aligning(world, local), dive))
    }

    /// Closes the map by flying into a window. The window gets focus right away, so typing
    /// goes to it while the camera is still landing.
    pub(super) fn leave(&mut self, to: Option<isize>, activate: bool) {
        self.leave_by(to, activate, AltTabStyle::Fly, true);
    }

    /// `style` is how to get there; `dock` prefers the window's preview beside home.
    pub(super) fn leave_by(&mut self, to: Option<isize>, activate: bool, style: AltTabStyle, dock: bool) {
        if self.mode != Mode::Shown {
            return;
        }
        let to = to.filter(|h| self.map.world.window_preview(*h).is_some());
        if to.is_none() && self.shell && activate {
            self.map.cam.fly_home();
            return; // nothing to go to; the map is the desktop
        }
        if to.is_some() {
            self.from_pin = to.filter(|_| dock);
        }
        let style = if to.is_some_and(|h| self.goes_instantly(h)) { AltTabStyle::Instant } else { style };
        self.map.palette.close();
        self.map.menu.open = false;
        self.map.search();
        self.map.selected = None;
        self.end_switching();
        let cam = to.filter(|_| style == AltTabStyle::Fly).and_then(|h| self.window_camera(h, dock));
        self.mode = Mode::Leaving { to: cam.map(|c| c.1) };
        if let Some((c, _)) = cam {
            self.map.cam.fly_scaled(c, 1.45);
        }
        if let (Some(h), true) = (to, activate) {
            self.activate_window(h);
        }
        if style == AltTabStyle::Instant {
            self.left();
        }
        self.moving = true;
    }

    fn left(&mut self) {
        self.soft = false;
        self.settle = None;
        self.thumbs.sync(&[]);
        self.map.hover = None;
        self.press = None;
        self.touch.clear();
        (self.map.touch_ring, self.map.widget_focus, self.map.photo_dragging) = (None, None, false);
        self.map.photo.close(); self.map.guide = false; self.map.tray_popup.close();
        self.map.cancel_card_drag();
        self.map.drop_block(false);
        unsafe {
            let _ = ShowWindow(self.hud, SW_HIDE);
            if self.shell {
                self.mode = Mode::Docked;
                self.map.fake_thumbs = true;
                self.jump_home();
                let _ = self.g.resize(&mut self.over, 64, 64);
                self.hud_shown = None;
                let _ = SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                self.dirty = true;
            } else {
                self.mode = Mode::Hidden;
                self.hidden_since = Some(Instant::now());
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.visible.store(false, Relaxed);
    }

    /// A point of the map in screen pixels.
    pub(super) fn on_screen(&self, p: Option<V2>) -> Option<(i32, i32)> {
        p.map(|p| ((self.mon.x + p.x) as i32, (self.mon.y + p.y) as i32))
    }

    /// Something else took the foreground, e.g. an app we launched or a dialog.
    pub(super) fn focus_moved(&mut self) {
        let front = unsafe { GetForegroundWindow() };
        if self.mode != Mode::Shown || front.is_invalid() || front == self.hwnd {
            return;
        }
        // The hidden window behind the menu of a tray icon. Something visible may still follow.
        if !unsafe { IsWindowVisible(front) }.as_bool() {
            self.check_focus = Some(Instant::now() + Duration::from_millis(150));
            return;
        }
        self.refresh_windows();
        if self.arriving.is_some_and(|t| Instant::now() < t) {
            return self.raise();
        }
        let topmost = unsafe { GetWindowLongW(front, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 };
        let known = self.map.world.window_preview(front.0 as isize).is_some();
        // Topmost popups (PowerToys, volume, IME) float above the map; leave it open for them.
        if known || !topmost {
            self.leave(known.then_some(front.0 as isize), false);
            if self.mode == Mode::Shown {
                self.mode = Mode::Leaving { to: None };
            }
            self.moving = true;
        }
    }
}

/// Clearly less than half of the monitor, so that a window snapped to one side is not small.
fn is_small(win: &R, mon: &R) -> bool {
    win.w * win.h < 0.4 * mon.w * mon.h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_is_small_and_half_a_screen_is_not() {
        let mon = R::new(0.0, 0.0, 2560.0, 1440.0);
        assert!(is_small(&R::new(320.0, 214.0, 982.0, 696.0), &mon));
        assert!(!is_small(&R::new(0.0, 24.0, 1280.0, 1376.0), &mon));
        assert!(!is_small(&mon, &mon));
    }
}
