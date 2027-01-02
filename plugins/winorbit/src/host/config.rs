//! Changing the configuration, with undo.
use orbit_core::command::pin_for;
use orbit_core::config::{MAX_TUNE, MIN_TUNE};
use orbit_core::{Command, Config, Input, V2};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HWND, POINT};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, DragQueryPoint, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{RemovePropW, SetPropW};

use super::Host;
use crate::store;
use crate::data::loader::Msg;
use crate::sys::shell::user_shell;
use crate::sys::{from_wide, handle, hook, keys, taskbar, tiling};
use crate::ui::world::{pin_thing, Thing};

/// As the shell the watchdog starts it. Then this start would only get in the way.
pub(super) fn wanted_at_sign_in() -> bool {
    let shell = user_shell().is_some_and(|s| s.to_lowercase().contains("orbital-watchdog"));
    !shell && store::load().0.start_with_windows
}

impl Host {
    /// Replaces the config, remembering the old one for undo.
    pub(super) fn edit(&mut self, next: Config) {
        if next == self.map.cfg {
            return;
        }
        let old = std::mem::replace(&mut self.map.cfg, next);
        self.undo.push(old);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.config_changed();
        self.refresh_options();
    }

    /// Shows the current settings in an open options menu.
    pub(super) fn refresh_options(&mut self) {
        if self.map.menu.open && self.map.menu.options {
            let now = self.map.options();
            self.map.menu.refresh(now);
        } else if let Some(group) = self.map.menu.add_pin.clone().filter(|_| self.map.menu.open) {
            let now = crate::ui::pin_menu::add_to_group_entries(&self.map, group);
            self.map.menu.refresh(now);
        } else if let Some((id, on)) = self.map.menu.block.clone().filter(|_| self.map.menu.open) {
            let now = self.map.block_entries(&id, on.as_ref());
            self.map.menu.refresh(now);
        }
    }

    /// Edits a copy of the config and puts it in place.
    pub(super) fn change(&mut self, f: impl FnOnce(&mut Config)) {
        let mut cfg = self.map.cfg.clone();
        f(&mut cfg);
        self.edit(cfg);
    }

    pub(super) fn config_changed(&mut self) {
        self.map.apply_theme();
        self.map.resync();
        let wanted = wanted(&self.map.cfg, self.shell);
        hook::retarget(self.hwnd, wanted);
        keys::publish(self.hwnd, wanted);
        self.size_controls(None);
        handle::set(home_handle(&self.map.cfg));
        crate::sys::pad::enable(self.map.cfg.controller);
        self.sync_taskbar();
        // Said later: the caller has its own message, which would replace this one.
        self.save_error = store::save(&self.map.cfg).err();
        self.moving = true;
    }

    pub(super) fn sync_taskbar(&self) {
        sync_taskbar_cfg(self.hwnd, &self.map.cfg, self.shell);
    }

    pub(super) fn tile(&mut self, on: bool) {
        let d1 = self.map.cfg.workspace1_desktop;
        self.map.assets.loader.task(move || {
            if on && d1 {
                let _ = tiling::set_desktop_workspace1(true);
            }
            Msg::Setting(tiling::set(on))
        });
    }

    pub(super) fn tiling_setting(&mut self, c: Command) {
        match c {
            Command::Tiling { on } => {
                self.change(|cfg| cfg.tiling = on);
                self.tile(on); // also without a change: it may have been ended with its own shortcut
            }
            Command::Workspace1Desktop { on } => {
                self.change(|cfg| cfg.workspace1_desktop = on);
                self.map.assets.loader.task(move || Msg::Setting(tiling::set_desktop_workspace1(on).map(|_| String::new())));
                self.refresh_windows();
                self.say(if on {
                    "Workspace 1 is now a non-tiled desktop for games & fallback windows"
                } else {
                    "Workspace 1 tiles like the other workspaces"
                });
            }
            Command::TaskbarOnWorkspace1 { on } => {
                self.change(|cfg| cfg.taskbar_on_workspace1 = on);
                self.refresh_windows();
                self.say(if on { "The taskbar shows only on Workspace 1 while tiling" } else { "Taskbar follows its global setting" });
            }
            _ => {}
        }
    }

    /// Activates a window, switching orbit-wm to Workspace 1 first if it is an unmanaged Workspace 1 fallback.
    pub(super) fn activate_window(&self, hwnd: isize) {
        let fallback = self.map.cfg.workspace1_desktop
            && self.map.src.windows.iter().find(|w| w.hwnd == hwnd).and_then(|w| w.space.as_ref()).is_some_and(|s| s.fallback);
        if fallback {
            tiling::go_workspace1();
        }
        crate::sys::windows::activate(hwnd);
    }

    /// Goes back one change, or forward again.
    pub(super) fn step_history(&mut self, undo: bool) {
        let (from, to) = if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        match from.pop() {
            Some(prev) => {
                let (tiled, d1) = (prev.tiling, prev.workspace1_desktop);
                let old = std::mem::replace(&mut self.map.cfg, prev);
                if old.workspace1_desktop != d1 {
                    self.map.assets.loader.task(move || Msg::Setting(tiling::set_desktop_workspace1(d1).map(|_| String::new())));
                }
                if old.tiling != tiled {
                    self.map.assets.loader.task(move || Msg::Setting(tiling::set(tiled)));
                }
                to.push(old);
                self.config_changed();
                self.say(if undo { "Undone" } else { "Redone" });
            }
            None => self.say(if undo { "Nothing to undo" } else { "Nothing to redo" }),
        }
    }

    pub(super) fn dropped(&mut self, h: HDROP) {
        let mut cfg = self.map.cfg.clone();
        let mut pt = POINT::default();
        let dest = unsafe { DragQueryPoint(h, &mut pt).as_bool() }
            .then(|| self.map.pin_block_at(V2 { x: pt.x as f64, y: pt.y as f64 }))
            .flatten()
            .flatten();
        let mut n = 0;
        unsafe {
            for i in 0..DragQueryFileW(h, u32::MAX, None) {
                let mut buf = [0u16; 1024];
                DragQueryFileW(h, i, Some(&mut buf));
                let path = from_wide(&buf);
                let mut pin = pin_for(&path, std::path::Path::new(&path).is_dir());
                pin.group = dest.as_deref().map(str::to_string);
                n += cfg.pin(pin) as usize;
            }
            DragFinish(h);
        }
        if n > 0 {
            self.edit(cfg);
            let where_ = crate::ui::pin_menu::group_label(dest.as_deref());
            self.say(format!("Pinned {} to {where_}", crate::ui::plural(n, "item")));
        }
    }

    pub(super) fn remove_widget(&mut self, id: &str) {
        let Some((title, side)) = self.map.cfg.widget(id).map(|w| (w.title.clone(), w.side)) else { return };
        if self.map.widget_focus.as_deref() == Some(id) {
            self.map.widget_focus = None;
            self.map.widget_draft.clear();
        }
        self.change(|cfg| {
            cfg.remove_widget(id);
        });
        let home_x = self.map.cam.home().0.x;
        let dx = self.map.cam.destination().0.x - home_x;
        let on_side = match side {
            orbit_core::Side::Left => dx < -self.map.world.bounds.w * 0.45,
            orbit_core::Side::Right => dx > self.map.world.bounds.w * 0.45,
        };
        if on_side {
            if !self.map.cfg.widgets.iter().any(|w| w.side == side) {
                self.map.cam.fly_home();
            } else if self.map.cam.destination().1 > self.map.cam.home_lz() + 0.05 {
                self.map.cam.fly(self.map.cam.wing(side == orbit_core::Side::Left));
            }
        }
        self.say(format!("Deleted {title}. Ctrl+Z to undo"));
    }

    pub(super) fn unpin_hovered(&mut self) {
        let Some(t) = self.map.hover.clone() else { return };
        if let Thing::Dock(command) = t {
            return self.run(Command::Undock { command: command.to_string() });
        }
        if let Thing::Cluster(id) = &t {
            if let Some(wid) = crate::ui::widgets::widget_id_of(id) {
                return self.remove_widget(wid);
            }
        }
        let mut cfg = self.map.cfg.clone();
        cfg.pins.retain(|p| pin_thing(&p.target) != t);
        if cfg.pins.len() < self.map.cfg.pins.len() {
            self.edit(cfg);
            self.say("Unpinned. Ctrl+Z to undo");
        }
    }
}

/// Syncs the tray collector (which mirrors `Shell_NotifyIcon` and forwards `SHAppBarMessage` to Explorer's
/// `Shell_TrayWnd`), updates taskbar hiding, and publishes `WinOrbitTaskbarWs1` so `orbit-wm` reclaims the hidden
/// taskbar edge on Workspaces 2+.
pub(super) fn sync_taskbar_cfg(hwnd: HWND, cfg: &Config, shell: bool) {
    let hide = cfg.hide_taskbar && !shell;
    let ws1 = cfg.taskbar_on_workspace1 && !shell;
    let active_ws1 = ws1 && !crate::sys::winrust::running();
    unsafe {
        if active_ws1 {
            let _ = SetPropW(hwnd, w!("WinOrbitTaskbarWs1"), HANDLE(1 as _));
        } else {
            let _ = RemovePropW(hwnd, w!("WinOrbitTaskbarWs1"));
        }
    }
    crate::sys::tray_host::sync((hide || ws1) && !crate::sys::winrust::running());
    taskbar::sync(hide, ws1);
    crate::sys::tiling::notify_work_area();
}

/// As the shell the map also stands in for what Explorer's keys open.
pub(super) fn wanted(cfg: &Config, shell: bool) -> hook::Wanted {
    hook::Wanted { alt_tab: cfg.alt_tab, win: cfg.win_key || shell, win_tab: shell }
}

/// Whoever only wants a mouse has no use for it.
pub(super) fn home_handle(cfg: &Config) -> bool {
    cfg.home_handle && cfg.input != Input::Mouse
}

/// A multiplier after one more step, within its limits. Lands on exactly 1 on the way.
pub(super) fn tuned(now: f64, by: f64) -> f64 {
    let v = (now * by).clamp(MIN_TUNE, MAX_TUNE);
    if (v - 1.0).abs() < 0.03 { 1.0 } else { v }
}
