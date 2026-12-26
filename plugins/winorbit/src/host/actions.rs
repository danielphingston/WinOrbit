//! What a click, a menu entry or a search result does, and opening things.
use std::time::Instant;

use orbit_core::{AltTabStyle, Command, Target};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::{Host, Mode};
use crate::data::ai;
use crate::data::loader::Msg;
use crate::data::sound::Ask;
use crate::data::steam::launch_url;
use crate::sys::windows as wins;
use crate::sys::{settings, shell};
use crate::ui::hud::Action;
use crate::ui::world::{Body, Spec, Thing};

impl Host {
    pub(super) fn say(&mut self, s: impl Into<String>) {
        self.map.say(s);
        self.moving = true;
    }

    pub(super) fn act(&mut self, a: Action) {
        self.moving = true;
        let from_palette = self.map.palette.open && a != Action::Search;
        if from_palette {
            self.map.palette.close();
            self.map.search();
        }
        match a {
            Action::Primary(Thing::Window(h)) | Action::Open(Thing::Window(h)) => {
                self.leave_by(Some(h), true, AltTabStyle::Fly, false)
            }
            Action::Primary(t) => self.primary(t),
            Action::Open(t) => self.open(t),
            Action::Close(h) => {
                if !wins::close(h) {
                    self.say("It runs as administrator. Turn on Options > Alt+Tab > Work over administrator windows");
                }
                self.last_poll = Instant::now() - std::time::Duration::from_millis(350);
            }
            Action::Terminal(dir) => {
                self.map.assets.loader.task(move || Msg::Done(shell::terminal(&dir).map(|_| "Opening terminal".into())))
            }
            Action::Fly(r) => self.map.cam.fly(self.map.cam.framing(r, 0.9)),
            Action::Home => self.map.cam.fly_home(),
            Action::Run(c) => self.run(c),
            Action::Ask(q) => {
                self.say("Asking AI…");
                self.map.assets.loader.task(move || Msg::Plan(ai::ask(&q)));
            }
            Action::Scale(id, k) => {
                if let Some(cfg) = self.map.scale_block(&id, k) {
                    self.edit(cfg);
                }
            }
            Action::ResetBlock(id) => {
                let mut cfg = self.map.cfg.clone();
                if cfg.unplace(&id) {
                    self.edit(cfg);
                }
            }
            Action::PickWallpaper => {
                // The map would cover the dialog. It comes back with the choice.
                if self.mode == Mode::Shown {
                    self.leave(self.came_from, true);
                }
                self.map.assets.loader.task(|| Msg::Picture(shell::pick_image()));
            }
            Action::WindowsWallpaper(p) => {
                self.map.assets.loader.task(move || Msg::Done(settings::set_windows_wallpaper(&p)))
            }
            Action::Level => {} // only dragged, see mouse_down
            Action::Mute => self.sound(Ask::Mute),
            Action::Output(id) => self.sound(Ask::Use(id.to_string())),
            Action::Unpin => self.unpin_hovered(),
            Action::Type(text) => {
                self.map.palette.open_with(text);
                self.map.search();
            }
            Action::Options => self.map.toggle_options(),
            Action::Power => self.map.power_menu(),
            Action::MenuRow(level, i) => {
                if let Some(a) = self.map.menu.choose(level, i) {
                    self.act(a);
                }
            }
            Action::Search => {
                if !self.map.palette.open {
                    self.map.palette.open_with("");
                    self.map.search();
                }
            }
        }
    }

    /// What clicking a card does, other than that of a window.
    fn primary(&mut self, t: Thing) {
        match t {
            t @ Thing::Dock(_) => match self.window_of(&t) {
                Some(h) => self.leave(Some(h), true),
                None => self.open(t),
            },
            t @ Thing::App(_) => {
                let running = self.map.world.items().find(|i| i.spec.thing == t).and_then(|i| match i.spec.body {
                    Body::App { running, .. } => running,
                    _ => None,
                });
                // Ctrl opens another instance.
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                match running.filter(|_| !ctrl) {
                    Some(h) => self.leave(Some(h), true),
                    None => self.open(t),
                }
            }
            t @ Thing::Link(_) => self.open(t),
            t => {
                self.map.fly_to(&t);
            }
        }
    }

    pub(super) fn open(&mut self, t: Thing) {
        let name = self.map.world.items().find(|i| i.spec.thing == t).map(|i| i.spec.title.clone());
        let (target, args) = match t {
            Thing::App(id) => (format!(r"shell:AppsFolder\{id}"), vec![]),
            Thing::Folder(p) | Thing::File(p) => (p.to_string(), vec![]),
            Thing::Game(id) => (launch_url(id), vec![]),
            Thing::Link(Target::Open { command, args }) => (command, args),
            Thing::Link(Target::Folder { path }) => (path, vec![]),
            Thing::Link(Target::PowerToys) => return self.run(Command::PowerToys),
            Thing::Dock(command) => (command.to_string(), vec![]),
            Thing::Window(_) | Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_) => return,
        };
        // Snipping Tool's capture depends on ShellAppRuntime being healthy. Ours always works.
        if self.shell && target.contains("Microsoft.ScreenSketch_") {
            return self.run(Command::Screenshot);
        }
        let name = name.unwrap_or_else(|| target.rsplit('\\').next().unwrap_or(&target).to_string());
        // ShellExecute can take seconds (network paths, UAC), so never on this thread. When
        // the new window takes focus, `focus_moved` flies into it.
        self.map.assets.loader.task(move || Msg::Done(shell::open(&target, &args).map(|_| format!("Opening {name}"))));
    }

    pub(super) fn hovered(&self) -> Option<Spec> {
        let t = self.map.hover.as_ref()?;
        self.map.world.items().find(|i| i.spec.thing == *t).map(|i| i.spec.clone())
    }

    /// The open window a card stands for.
    pub(super) fn window_of(&self, t: &Thing) -> Option<isize> {
        if let Thing::Window(h) = t {
            return Some(*h);
        }
        self.map.world.items().find(|i| i.spec.thing == *t).and_then(|i| match &i.spec.body {
            Body::Window(w) => Some(w.hwnd),
            _ => None,
        })
    }
}
