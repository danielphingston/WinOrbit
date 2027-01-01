//! Keeping the map up to date: data, theme, toast, clock and animation steps.
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use orbit_core::config::Colours;
use orbit_core::theme::parse_hex;
use orbit_core::{smooth, Motion, Theme};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_LONGDATE, ENUM_DATE_FORMATS_FLAGS, TIME_NOSECONDS};

use super::Map;
use crate::data::loader::{App, ImgSrc, Job, Msg};
use crate::sys::from_wide;
use crate::sys::shell::unix;
use crate::sys::windows::Win;
use crate::ui::palette;

const TOAST: f64 = 3.2;
/// From this much zoom on the wallpaper is dimmed so far that it shows no light.
pub(super) const NEAR: f64 = 3.0;

fn same_apps(a: &[App], b: &[App]) -> bool {
    fn ids(v: &[App]) -> HashSet<&str> {
        v.iter().map(|x| &*x.id).collect()
    }
    a.len() == b.len() && ids(a) == ids(b)
}

impl Map {
    /// Call after any change to the config or the data sources.
    pub fn resync(&mut self) {
        let motion = if self.still { Motion::Off } else { self.cfg.motion };
        self.cam.feel = motion.feel(self.cfg.motion_speed);
        self.world.pace = self.cam.feel.cards;
        self.wallpaper_src = self.cfg.wallpaper.as_deref().map(|p| ImgSrc::File(p.into()));
        let v = &self.cfg.visualiser;
        if let Some(p) = self.cfg.wallpaper.as_deref().filter(|_| v.effect.ring() && v.colours == Colours::Wallpaper) {
            if self.pulse.paper.as_ref().is_none_or(|t| *t.0 != *p) {
                self.assets.loader.request(Job::Tints(p.into()));
            }
        }
        self.world.sync(&self.cfg, &self.src, unix(std::time::SystemTime::now()));
        self.cam.set_world(self.world.bounds);
        let left = self.cfg.widgets.iter().any(|w| w.side == orbit_core::Side::Left);
        let right = self.cfg.widgets.iter().any(|w| w.side == orbit_core::Side::Right);
        self.cam.set_wings(left, right);
        if self.palette.open {
            self.search();
        }
    }

    pub fn apply_theme(&mut self) {
        let t = self.themes.iter().find(|t| t.id == self.cfg.theme).unwrap_or(&self.themes[0]);
        let mut next = t.theme;
        if let Some(c) = self.cfg.accent.as_deref().and_then(parse_hex) {
            next.accent = c;
        }
        self.theme_from = self.theme_now();
        self.theme = next;
        self.theme_t = 0.0;
    }

    pub fn theme_now(&self) -> Theme {
        if self.theme_t >= 1.0 {
            return self.theme;
        }
        self.theme_from.lerp(&self.theme, smooth(0.0, 1.0, self.theme_t) as f32)
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), self.now));
    }

    /// Changes whenever the HUD would look different; `None` while it is animating.
    pub fn hud_state(&self) -> Option<u64> {
        if self.theme_t < 1.0
            || self.menu.visible()
            || self.palette.open
            || self.palette.show.x > 0.01
            || self.toast.is_some()
            || self.stats.is_some()
            || self.card_drag.is_some()
            || self.touch_ring.is_some()
            || self.photo.visible()
            || self.tray_popup.visible()
        {
            return None;
        }
        if self.unfold.x != self.cfg.buttons_open as u8 as f64 || self.finger.x != self.touch as u8 as f64 || self.split.is_some() {
            return None;
        }
        let mut h = std::hash::DefaultHasher::new();
        for c in &self.crumbs {
            c.title.hash(&mut h);
        }
        let title = self.selected.and_then(|s| self.world.windows().find(|w| w.1.hwnd == s)).map(|w| &w.1.title);
        let wing_slot = ((self.cam.c.x - self.cam.home().0.x) / self.world.bounds.w.max(1.0) * 2.0).round() as i32;
        let has_w = (self.cfg.widgets.iter().any(|w| w.side == orbit_core::Side::Left), self.cfg.widgets.iter().any(|w| w.side == orbit_core::Side::Right));
        (self.selected, self.staying, title, self.cfg.view.label(), self.barless, self.tray, self.cfg.buttons_open, self.vp.w as u32, self.vp.h as u32, wing_slot, has_w, self.over_button(self.pointer)).hash(&mut h);
        (self.guide, self.touch, self.cfg.status_icons, self.sound, self.tele.link, self.tele.battery).hash(&mut h);
        Some(h.finish())
    }

    pub fn toast_now(&self) -> Option<(String, f64)> {
        let (t, at) = self.toast.as_ref()?;
        let age = self.now - at;
        Some((t.clone(), smooth(0.0, 0.15, age) * (1.0 - smooth(TOAST - 0.4, TOAST, age))))
    }

    pub fn search(&mut self) {
        let names: Vec<(String, String)> = self.themes.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
        self.palette.update(&self.world, &self.src.apps, &names, &self.cfg.widgets);
        let q = self.palette.text.trim().to_lowercase();
        self.world.light(|s| q.is_empty() || palette::matches(&q, s).is_some());
    }

    pub fn set_windows(&mut self, w: Vec<Win>) -> bool {
        if self.src.windows == w {
            return false;
        }
        self.pictures.retain(|h, _| w.iter().any(|w| w.hwnd == *h && w.minimized));
        self.src.windows = w;
        self.resync();
        true
    }

    /// Returns true when the message changed something visible, or the message back when it
    /// is for the host.
    pub fn accept(&mut self, m: Msg) -> Result<bool, Msg> {
        match self.assets.accept(m) {
            None => return Ok(true),
            Some(Msg::Apps(v)) => {
                // The order follows use. Cards must not trade places before the user's eyes.
                if !std::mem::take(&mut self.reorder) && same_apps(&self.src.apps, &v) {
                    return Ok(false);
                }
                self.src.apps = v;
            }
            Some(Msg::Games(v)) => self.src.library = v,
            Some(Msg::Recents(v)) => self.src.recents = v,
            Some(Msg::Telemetry(t)) => {
                self.tele = t;
                match self.tele.sound {
                    Some(s) => self.heard(s),
                    None => self.sound = None,
                }
                self.insights = crate::ui::hub::insights(&self.tele);
                self.tick_clock();
                return Ok(true);
            }
            Some(Msg::Album(a)) => {
                self.photo.arrived(a);
                return Ok(true);
            }
            Some(Msg::Pages(path, pages)) => {
                self.photo.paged(path, pages);
                return Ok(true);
            }
            Some(Msg::Facts(f)) => {
                self.photo.learned(f);
                return Ok(true);
            }
            Some(Msg::Heard(s)) => {
                self.pulse.now = *s;
                return Ok(self.pulses());
            }
            Some(Msg::Tints(Some(path), t)) => {
                self.pulse.paper = Some((path, t));
                return Ok(true);
            }
            Some(Msg::Tints(None, t)) => {
                self.pulse.cover = t;
                return Ok(true);
            }
            Some(other) => return Err(other),
        }
        self.resync();
        Ok(true)
    }

    /// Whether anything on the screen would move to music now. Up close nothing does.
    pub fn pulses(&self) -> bool {
        let e = self.cfg.visualiser.effect;
        let near = self.cam.lz - self.cam.home_lz();
        near < NEAR && (e.ring() || (e.wallpaper() && self.wallpaper_src.is_some()))
    }

    /// Local time and date in the user's own format.
    pub fn tick_clock(&mut self) {
        let mut buf = [0u16; 80];
        unsafe {
            GetTimeFormatEx(None, TIME_NOSECONDS, None, None, Some(&mut buf));
            self.clock.0 = from_wide(&buf);
            buf = [0; 80];
            GetDateFormatEx(None, ENUM_DATE_FORMATS_FLAGS(DATE_LONGDATE.0), None, None, Some(&mut buf), None);
            self.clock.1 = from_wide(&buf);
        }
    }

    /// Real time in seconds, for what waits rather than moves: toasts, double-clicks, refreshing.
    pub fn set_now(&mut self, now: f64) {
        self.now = now;
        self.assets.now = now;
    }

    /// Advances every animation. Returns true while anything still moves.
    pub fn step(&mut self, dt: f64) -> bool {
        let mut moving = self.cam.step(dt);
        moving |= self.world.step(dt);
        moving |= self.palette.show.settle(self.palette.open as u8 as f64, 26.0, dt, 0.004);
        moving |= self.unfold.settle(self.cfg.buttons_open as u8 as f64, 22.0, dt, 0.004);
        moving |= self.finger.settle(self.touch as u8 as f64, 24.0, dt, 0.004);
        moving |= self.step_menu(dt);
        moving |= self.tray_popup.tick(dt);
        moving |= self.tick_photo(dt);
        moving |= self.assets.reader.step(dt);
        if self.theme_t < 1.0 {
            self.theme_t += dt / 0.35;
            moving = true;
        }
        if let Some((_, at)) = self.toast {
            let age = self.now - at;
            if age > TOAST {
                self.toast = None;
            }
            moving |= !(0.2..TOAST - 0.45).contains(&age);
        }
        moving | self.assets.busy
    }

    /// Seconds until something changes by itself although nothing is moving.
    pub fn next_change(&self) -> Option<f64> {
        let toast = self.toast.as_ref().map(|(_, at)| (TOAST - 0.44 - (self.now - at)).max(0.0));
        [toast, self.photo.next_change()].into_iter().flatten().reduce(f64::min)
    }
}
