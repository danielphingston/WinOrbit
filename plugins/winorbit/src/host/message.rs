//! Hands each message to the code that handles it.
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use orbit_core::{Command, R, V2};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;
use windows::Win32::UI::Shell::HDROP;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{hangs, touch, Host, Mode};
use crate::data::loader::{Msg, WM_DATA};
use crate::sys::hook::{WM_ALTTAB, WM_ALTTAB_END, WM_OVERVIEW, WM_TOGGLE};
use crate::sys::pad::WM_PAD;
use crate::sys::shellkeys;
use crate::sys::tray::{WM_TASKBAR, WM_TRAY};
use crate::ui::world::{Thing, WINDOWS};

impl Host {
    pub(super) fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) {
        // From here on the user decides what is in front.
        if !matches!(m, WM_DATA | WM_ACTIVATE | WM_TASKBAR | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_MOUSEMOVE | WM_CAPTURECHANGED) {
            self.arriving = None;
        }
        match m {
            WM_DATA => self.data_arrived(),
            WM_TOGGLE => self.toggle(w.0 == 1),
            WM_ALTTAB => self.alt_tab(w.0 as isize as i32),
            WM_ALTTAB_END => self.alt_tab_end(w.0 == 1),
            WM_HOTKEY => {
                if let Some(what) = shellkeys::action(w.0) {
                    self.shell_key(what);
                }
            }
            WM_OVERVIEW => self.overview(),
            WM_TRAY => match l.0 as u32 {
                WM_LBUTTONUP => self.summon(None),
                WM_RBUTTONUP => self.quit |= self.tray.as_ref().is_some_and(|t| hangs::waiting(|| t.menu())),
                _ => {}
            },
            WM_TASKBAR => {
                if let Some(t) = &self.tray {
                    t.show();
                }
            }
            WM_ACTIVATE => self.activated(w.0 & 0xFFFF != 0),
            WM_DISPLAYCHANGE => self.display_changed(),
            WM_SETTINGCHANGE => self.look_at_wallpaper(),
            WM_CLOSE => {
                if !self.shell {
                    self.quit = true;
                }
            }
            WM_DROPFILES => self.dropped(HDROP(w.0 as _)),
            WM_CAPTURECHANGED => self.capture_lost(),
            touch::WM_POINTERDOWN if self.mode == Mode::Docked => {
                self.activated(true);
                self.input(m, w, l);
            }
            _ if self.mode != Mode::Shown => {}
            _ => self.input(m, w, l),
        }
    }

    /// Mouse, touch and keyboard, which only count while the map is shown.
    fn input(&mut self, m: u32, w: WPARAM, l: LPARAM) {
        let pos = || V2 { x: (l.0 & 0xFFFF) as i16 as f64, y: (l.0 >> 16 & 0xFFFF) as i16 as f64 };
        let screen_pos = || V2 {
            x: (l.0 & 0xFFFF) as i16 as f64 - self.mon.x,
            y: (l.0 >> 16 & 0xFFFF) as i16 as f64 - self.mon.y,
        };
        match m {
            WM_MOUSEMOVE => {
                self.mouse_seen(pos());
                self.mouse_move(pos());
            }
            WM_XBUTTONUP if w.0 >> 16 & 0xFFFF == XBUTTON1 as usize => self.back_button(),
            WM_LBUTTONDOWN => self.mouse_down(pos()),
            WM_LBUTTONUP => self.mouse_up(pos()),
            WM_LBUTTONDBLCLK => self.double_click(),
            WM_RBUTTONUP => self.right_click(pos()),
            WM_MBUTTONUP => self.middle_click(pos()),
            touch::WM_POINTERDOWN => self.touch_down(w.0 as u32 & 0xFFFF, screen_pos()),
            touch::WM_POINTERUPDATE => self.touch_move(w.0 as u32 & 0xFFFF, screen_pos()),
            touch::WM_POINTERUP => self.touch_up(w.0 as u32 & 0xFFFF, screen_pos(), false),
            touch::WM_POINTERCAPTURECHANGED => self.touch_up(w.0 as u32 & 0xFFFF, screen_pos(), true),
            WM_MOUSEWHEEL => {
                const SHIFT: usize = 4;
                const CTRL: usize = 8;
                let notches = (w.0 >> 16) as u16 as i16 as f64 / 120.0;
                self.fresh = self.reading.0.elapsed().as_millis() > 300;
                self.reading.0 = Instant::now();
                if self.wheel_sounds(notches) {
                    return;
                }
                if w.0 & (SHIFT | CTRL) != 0 || !self.wheel_reads(notches) {
                    self.wheel(notches, w.0 & SHIFT != 0);
                }
            }
            WM_KEYDOWN => self.key(VIRTUAL_KEY(w.0 as u16)),
            WM_CHAR => self.char(w.0 as u16),
            WM_PAD => self.pad_pressed(w.0 as u16),
            _ => {}
        }
    }

    fn data_arrived(&mut self) {
        self.map.assets.loader.out.ack();
        while let Ok(m) = self.rx.try_recv() {
            match self.map.accept(m) {
                Ok(changed) => self.dirty |= changed,
                Err(Msg::Plan(p)) => self.apply_plan(p),
                Err(Msg::Done(Ok(s))) if s.is_empty() => {}
                Err(Msg::Picture(Some(path))) => {
                    self.run(Command::Wallpaper { path: Some(path) });
                    if self.mode == Mode::Hidden {
                        self.summon(None);
                    }
                }
                Err(Msg::PickedPin(Some(path), group, is_dir)) => {
                    let mut pin = orbit_core::command::pin_for(&path, is_dir);
                    pin.group = group;
                    self.run(Command::Pin { pin });
                    if self.mode == Mode::Hidden {
                        self.summon(None);
                    }
                }
                Err(Msg::PickedPin(None, _, _)) => {
                    if self.mode == Mode::Hidden {
                        self.summon(None);
                    }
                }
                Err(Msg::Paper(p)) => self.wallpaper_seen(p),
                Err(Msg::Pictures(frame, seen)) => self.pictures_seen(frame, seen),
                Err(Msg::Done(r)) => self.say(r.unwrap_or_else(|e| e)),
                Err(Msg::Sound(r)) => self.sound_changed(r),
                Err(Msg::SoundMenu(now, outputs)) => {
                    self.map.sound_menu(now, outputs);
                    self.moving = true;
                }
                Err(Msg::Setting(r)) => {
                    self.refresh_options();
                    self.say(r.unwrap_or_else(|e| e));
                }
                Err(_) => {}
            }
        }
    }

    /// Opens or closes the map. With `home` it first goes back there from anywhere else on it.
    pub(super) fn toggle(&mut self, home: bool) {
        // The elevated listener and our own hook can both report the same key press.
        if self.last_toggle.is_some_and(|t| t.elapsed().as_millis() < 60) {
            return;
        }
        self.last_toggle = Some(Instant::now());
        match self.mode {
            Mode::Shown if home && !self.map.at_home() => {
                self.map.palette.close();
                self.map.menu.open = false;
                self.map.search();
                self.map.selected = None;
                self.end_switching();
                self.map.cam.fly_home();
                self.moving = true;
            }
            Mode::Shown => self.go_back(),
            _ => self.summon(None),
        }
    }

    fn overview(&mut self) {
        if self.mode == Mode::Shown {
            self.go_back();
        } else {
            self.summon(None);
            self.map.fly_to(&Thing::Cluster(WINDOWS.into()));
        }
    }

    fn activated(&mut self, active: bool) {
        if !active {
            if self.mode == Mode::Shown && self.map.selected.is_none() {
                self.check_focus = Some(Instant::now() + std::time::Duration::from_millis(80));
            }
        } else if self.mode == Mode::Docked {
            self.mode = Mode::Shown;
            self.map.fake_thumbs = false;
            let (w, h) = self.main.size;
            if self.over.size != (w, h) {
                let _ = self.g.resize(&mut self.over, w, h);
                self.hud_shown = None;
            }
            self.visible.store(true, Relaxed);
            self.sampler.unpark();
            self.refresh_windows();
            self.raise();
            self.dirty = true;
        }
    }

    fn display_changed(&mut self) {
        self.mon = R::default();
        if self.mode != Mode::Hidden {
            self.cover_monitor(self.hwnd);
            self.map.world.snap();
            self.map.cam.fly_home();
            self.moving = true;
        }
    }
}
