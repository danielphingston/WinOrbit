//! Carrying out commands from the palette, the keyboard, menus and the AI.
use orbit_core::config::{Dock, Pin};
use orbit_core::command::Panel;
use orbit_core::{Command, Side};

use super::config::tuned;
use super::{Host, Mode};
use crate::data::ai;
use crate::data::loader::Msg;
use crate::data::sound::Ask;
use crate::sys::{keys, panels, settings, shell, winrust};

impl Host {
    pub(super) fn apply_plan(&mut self, p: Result<ai::Plan, String>) {
        match p {
            Ok(plan) => {
                for c in plan.commands {
                    self.run(c);
                }
                self.say(plan.explanation);
            }
            Err(e) => self.say(e),
        }
    }

    pub(super) fn run(&mut self, c: Command) {
        let task = |s: &Self, f: fn() -> Result<String, String>| s.map.assets.loader.task(move || Msg::Done(f()));
        match c {
            Command::Theme { id } => self.change(|cfg| (cfg.theme, cfg.accent) = (id, None)),
            Command::Accent { hex } => self.change(|cfg| cfg.accent = Some(hex)),
            Command::View { view } => {
                self.change(|cfg| cfg.view = view);
                self.map.cam.fly_home();
            }
            Command::Pin { pin } => self.pin(pin),
            Command::Group { name } => {
                let added = !self.map.cfg.groups.contains(&name);
                self.change(|cfg| {
                    if !cfg.groups.contains(&name) {
                        cfg.groups.push(name.clone());
                    }
                });
                if added {
                    self.say(format!("Created group \"{name}\" — click + or drag apps & folders into it"));
                }
            }
            Command::AltTab { on } => {
                self.change(|cfg| cfg.alt_tab = on);
                self.say(if on { "Alt+Tab opens the map" } else { "Alt+Tab is back to Windows" });
            }
            Command::AltTabStyle { style } => {
                self.change(|cfg| cfg.alt_tab_style = style);
                self.say(format!("Alt+Tab animation: {}", style.label()));
            }
            Command::WheelMode { mode } => {
                self.change(|cfg| cfg.wheel_mode = mode);
                self.say(format!("Scrolling: {}", mode.label()));
            }
            Command::Screenshot => self.leave_for_capture(Panel::Snip),
            Command::HoldToStay { on } => {
                self.change(|cfg| cfg.hold_to_stay = on);
                self.say(if on { "Holding Alt+Tab keeps the map open" } else { "Releasing Alt always switches" });
            }
            Command::Motion { preset } => {
                self.change(|cfg| (cfg.motion, cfg.motion_speed) = (preset, 1.0));
                self.say(match preset {
                    _ if self.map.still => "Animation effects are off in Windows, so nothing moves here either".into(),
                    _ => format!("Motion: {}", preset.label()),
                });
            }
            Command::MotionSpeed { by } => {
                let speed = tuned(self.map.cfg.motion_speed, by);
                self.change(|cfg| cfg.motion_speed = speed);
                self.say(format!("Motion speed {:.0}%", speed * 100.0));
            }
            Command::WheelZoom { by } => {
                let zoom = tuned(self.map.cfg.wheel_zoom, by);
                self.change(|cfg| cfg.wheel_zoom = zoom);
                self.say(format!("Wheel zoom {:.0}%", zoom * 100.0));
            }
            Command::Dock { dock } => self.dock(dock),
            Command::Undock { command } => {
                self.change(|cfg| cfg.docks.retain(|d| d.command != command));
                self.say("Removed. Ctrl+Z to undo");
            }
            Command::LivePreviews { on } => {
                self.change(|cfg| cfg.live_previews = on);
                self.say(if on { "All windows stay live on the map" } else { "Covered windows may stand still on the map" });
            }
            Command::WinKey { on } => {
                self.change(|cfg| cfg.win_key = on);
                self.say(if on { "The Windows key opens home" } else { "The Windows key opens Start" });
            }
            Command::StartWithWindows { on } => {
                self.change(|cfg| cfg.start_with_windows = on);
                self.say(if on { "WinOrbit starts when you sign in" } else { "WinOrbit no longer starts by itself" });
            }
            Command::OpenAtSignIn { on } => {
                self.change(|cfg| cfg.open_at_sign_in = on);
                self.say(if on { "The map opens when you sign in" } else { "After sign-in the map waits hidden" });
            }
            Command::Controller { on } => {
                self.change(|cfg| cfg.controller = on);
                self.say(if on { "Hold View and Menu together to open the map" } else { "Controllers are ignored" });
            }
            Command::Input { .. } | Command::HomeHandle { .. } | Command::TouchKeyboard { .. } | Command::Guide => self.touch_setting(c),
            Command::StatusIcons { on } => self.change(|cfg| cfg.status_icons = on),
            Command::Buttons { on } => self.change(|cfg| cfg.buttons_open = on),
            Command::SmallInstant { on } => {
                self.change(|cfg| cfg.small_instant = on);
                self.say(if on { "Small windows switch instantly" } else { "Small windows are animated like the others" });
            }
            Command::ScrollOpens { on } => {
                self.change(|cfg| cfg.scroll_opens = on);
                self.say(if on { "One more scroll opens what fills the view" } else { "Scrolling no longer opens things" });
            }
            Command::InlinePhotoViewer { on } => {
                self.change(|cfg| cfg.inline_photo_viewer = on);
                self.say(if on { "Photos open inside Home with swipe browsing" } else { "Photos open in Windows' default app" });
            }
            Command::AddWidget { kind, side, title } => {
                let id = {
                    let mut cfg = self.map.cfg.clone();
                    let id = cfg.add_widget(kind, side, &title);
                    self.edit(cfg);
                    id
                };
                self.map.widget_focus = Some(id.into());
                self.map.widget_draft.clear();
                self.map.cam.fly(self.map.cam.wing(side == Side::Left));
                self.say(format!("Added {title} to the {} wing — pan or swipe to switch", side.label()));
            }
            Command::RemoveWidget { id } => {
                if self.map.widget_focus.as_deref() == Some(id.as_str()) {
                    self.map.widget_focus = None;
                    self.map.widget_draft.clear();
                }
                self.change(|cfg| {
                    cfg.remove_widget(&id);
                });
                self.say("Widget removed. Ctrl+Z to undo");
            }
            Command::MoveWidget { id, side } => {
                self.change(|cfg| {
                    cfg.move_widget_side(&id, side);
                });
                self.map.cam.fly(self.map.cam.wing(side == Side::Left));
                self.say(format!("Moved widget to the {} wing", side.label()));
            }
            Command::Tiling { on } => {
                self.change(|cfg| cfg.tiling = on);
                self.tile(on); // also without a change: it may have been ended with its own shortcut
            }
            Command::HideTaskbar { on } => {
                self.change(|cfg| cfg.hide_taskbar = on);
                self.refresh_windows();
                self.say(if on { "The taskbar is hidden while WinOrbit runs" } else { "The taskbar comes back" });
            }
            Command::BottomHome { ms } => {
                self.change(|cfg| cfg.bottom_home_ms = ms);
                self.say(match ms {
                    None => "Bottom edge opens home only without a taskbar".into(),
                    Some(0) => "Bottom edge opens home: off".into(),
                    Some(ms) => format!("Bottom edge opens home after {ms} ms"),
                });
            }
            Command::Panel { panel: panel @ (Panel::Record | Panel::Snip) } => self.leave_for_capture(panel),
            Command::Panel { panel: Panel::Sound } => self.sound(Ask::Menu),
            Command::Panel { panel: Panel::Tray } if !winrust::running() => {
                if self.map.tray_popup.open {
                    self.map.tray_popup.close();
                } else {
                    let anchor = self.map.tray_button().unwrap_or(orbit_core::V2 { x: self.map.vp.w - 140.0 * self.map.s, y: self.map.vp.h - 42.0 * self.map.s });
                    let items = crate::sys::tray_host::snapshot(self.on_screen(Some(anchor)));
                    self.map.menu.open = false;
                    self.map.tray_popup.open_at(anchor, items);
                }
                self.moving = true;
            }
            Command::Panel { panel } => {
                if let Err(e) = panels::open(panel, self.on_screen(self.map.tray_button())) {
                    self.say(e);
                }
            }
            Command::ShowBar { on } => {
                winrust::show_bar(on);
                self.refresh_options();
            }
            Command::ResetBlocks => self.reset_blocks(),
            Command::ShowBlock { id, on } => {
                self.change(|cfg| cfg.show_block(&id, on));
                if !on {
                    self.say("Removed. Ctrl+Z to undo, or Options > Blocks");
                }
            }
            Command::GameSet { title, on } => {
                self.change(|cfg| cfg.show_games(&title, on));
                if !on {
                    self.say(format!("{title} is hidden. Ctrl+Z to undo"));
                }
            }
            Command::Wallpaper { path } => {
                self.say(if path.is_some() { "Wallpaper set" } else { "Wallpaper removed" });
                self.change(|cfg| {
                    cfg.wallpaper = path;
                    cfg.wallpaper_follows = Some(false);
                });
            }
            Command::WallpaperOfWindows => {
                self.say("Home now has the wallpaper of Windows");
                self.change(|cfg| cfg.wallpaper_follows = Some(true));
                self.look_at_wallpaper();
            }
            Command::WallpaperDim { by } => {
                self.change(|cfg| cfg.wallpaper_dim = (cfg.wallpaper_dim + by).clamp(0.0, 0.9));
            }
            Command::Visualiser { .. }
            | Command::VisualColours { .. }
            | Command::VisualStrength { .. }
            | Command::VisualFrames { .. }
            | Command::VisualCalm { .. }
            | Command::VisualPlayersOnly { .. } => self.visualise(c),
            Command::AdminWindows { on } => {
                self.map.assets.loader.task(move || Msg::Setting(keys::set_up(on)));
            }
            Command::PowerPlan { plan } => {
                self.map.assets.loader.task(move || Msg::Done(settings::power_plan(plan)));
            }
            Command::DarkMode { on } => self.map.assets.loader.task(move || Msg::Done(settings::dark_mode(on))),
            Command::GameMode { on } => self.map.assets.loader.task(move || Msg::Done(settings::game_mode(on))),
            Command::Undo => self.step_history(true),
            Command::Redo => self.step_history(false),
            Command::Rescan => {
                self.map.rescan();
                self.say("Rescanning apps and games");
            }
            Command::PowerToys => {
                if let Err(e) = shell::powertoys() {
                    self.say(e);
                }
            }
            Command::Lock => task(self, settings::lock),
            Command::Sleep => task(self, settings::sleep),
            Command::Restart => task(self, || settings::shut_down(true)),
            Command::ShutDown => task(self, || settings::shut_down(false)),
            Command::Quit => self.quit = true,
        }
    }

    fn pin(&mut self, pin: Pin) {
        let mut cfg = self.map.cfg.clone();
        if let Some(g) = &pin.group {
            if !cfg.groups.contains(g) {
                cfg.groups.push(g.clone());
            }
        }
        let name = pin.title.clone();
        let dest = crate::ui::pin_menu::group_label(pin.group.as_deref()).to_string();
        let new = cfg.pin(pin);
        self.edit(cfg);
        self.say(if new { format!("Pinned {name} to {dest}") } else { format!("{name} is already in {dest}") });
    }

    fn dock(&mut self, dock: Dock) {
        let mut cfg = self.map.cfg.clone();
        let text = format!("{} now lives on the {}", dock.title, dock.side.label());
        match cfg.dock(dock) {
            Ok(()) => {
                self.edit(cfg);
                self.map.cam.fly_home();
                self.say(text);
            }
            Err(e) => self.say(e),
        }
    }

    fn reset_blocks(&mut self) {
        let mut cfg = self.map.cfg.clone();
        if cfg.placed.remove(&cfg.layout(self.map.world.upright)).is_none() {
            return self.say("Nothing has been moved in this layout");
        }
        self.edit(cfg);
        self.say("Blocks are back in place. Ctrl+Z to undo");
    }

    /// Takes a picture or a recording of the screen without the map on it.
    fn leave_for_capture(&mut self, panel: Panel) {
        // Give the map time to get out of the picture.
        self.go_back();
        if self.mode == Mode::Shown {
            self.mode = Mode::Leaving { to: None };
            self.moving = true;
        }
        self.map.assets.loader.task(move || {
            std::thread::sleep(std::time::Duration::from_millis(450));
            Msg::Done(panels::open(panel, None).map(|_| String::new()))
        });
    }
}
