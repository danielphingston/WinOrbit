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
use crate::ui::photo_viewer::PhotoAct;
use crate::ui::widgets::WidgetAct;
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
            Action::Split(h, side) => self.split(h, side),
            Action::Terminal(dir) => {
                self.map.assets.loader.task(move || Msg::Done(shell::terminal(&dir).map(|_| "Opening terminal".into())))
            }
            Action::Fly(r) => self.map.cam.fly(self.map.cam.framing(r, 0.9)),
            Action::Home => self.map.cam.fly_home(),
            Action::Back => {
                if !self.map.up() {
                    self.map.cam.fly_home();
                }
            }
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
                if cfg.unplace(&id, self.map.world.upright) {
                    self.edit(cfg);
                }
            }
            Action::PickWallpaper => {
                // The map would cover the dialog. It comes back with the choice.
                if self.mode == Mode::Shown {
                    self.go_back();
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
            Action::UnpinTarget(t) => self.unpin_thing(&t),
            Action::MovePin(t, group) => self.move_pin_to(&t, group.as_deref()),
            Action::AddPinMenu(group) => {
                let entries = crate::ui::pin_menu::add_to_group_entries(&self.map, group.clone());
                self.map.menu.open(self.mouse, false, entries);
                self.map.menu.add_pin = Some(group);
            }
            Action::PickFolder(group) => self.pick_pin(group.map(|g| g.to_string()), true),
            Action::PickFile(group) => self.pick_pin(group.map(|g| g.to_string()), false),
            Action::DeleteGroup(name) => {
                let mut cfg = self.map.cfg.clone();
                if cfg.delete_group(&name) {
                    self.edit(cfg);
                    self.say(format!("Removed group {name} (pins kept in Pinned). Ctrl+Z to undo"));
                }
            }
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
                    self.map.widget_focus = None;
                    self.map.palette.open_with("");
                    self.map.search();
                }
            }
            Action::Widget(act) => self.widget_act(act),
            Action::Photo(act) => self.photo_act(act),
            Action::ViewPhoto(path) => {
                self.map.photo.open_path(&path);
                self.moving = true;
            }
            Action::OpenExternal(path) => self.open_external(&path),
            Action::Wing(side) => self.map.cam.fly(self.map.cam.wing(side == orbit_core::Side::Left)),
            Action::Tray(crate::ui::tray_popup::TrayAct::Click(hwnd, uid)) => {
                let pos = self.on_screen(Some(self.mouse)).unwrap_or((0, 0));
                self.map.tray_popup.close();
                crate::sys::tray_host::click(hwnd, uid, true, pos);
            }
            Action::Tray(crate::ui::tray_popup::TrayAct::Panel) => {}
        }
    }

    fn widget_act(&mut self, act: WidgetAct) {
        match act {
            WidgetAct::Focus(id) => {
                if self.map.widget_focus.as_ref() != Some(&id) {
                    self.map.widget_draft.clear();
                }
                (self.map.widget_focus, self.dirty) = (Some(id), true);
            }
            WidgetAct::Toggle(id, idx) => self.change(|cfg| {
                if let Some(i) = cfg.widget_mut(&id).and_then(|w| w.items.get_mut(idx)) { i.done = !i.done; }
            }),
            WidgetAct::DeleteItem(id, idx) => self.change(|cfg| {
                if let Some(w) = cfg.widget_mut(&id).filter(|w| idx < w.items.len()) { w.items.remove(idx); }
            }),
            WidgetAct::ClearDone(id) => self.change(|cfg| {
                if let Some(w) = cfg.widget_mut(&id) { w.items.retain(|i| !i.done); }
            }),
            WidgetAct::MoveSide(id, side) => self.run(Command::MoveWidget { id: id.to_string(), side }),
            WidgetAct::Remove(id) => self.run(Command::RemoveWidget { id: id.to_string() }),
        }
    }

    fn photo_act(&mut self, act: PhotoAct) {
        match act {
            PhotoAct::Prev => { self.map.photo.step(-1, self.map.vp.w); }
            PhotoAct::Next => { self.map.photo.step(1, self.map.vp.w); }
            PhotoAct::Close | PhotoAct::Backdrop => self.map.photo.close(),
            PhotoAct::OpenExternal => {
                if let Some(p) = self.map.photo.current().cloned() {
                    self.map.photo.close();
                    self.open_external(&p);
                }
            }
            PhotoAct::Body => {}
        }
        self.moving = true;
    }

    pub(super) fn open_external(&mut self, path: &str) {
        let name = path.rsplit('\\').next().unwrap_or(path).to_string();
        let target = path.to_string();
        self.map.assets.loader.task(move || Msg::Done(shell::open(&target, &[]).map(|_| format!("Opening {name}"))));
    }

    /// What clicking a card does, other than that of a window.
    fn primary(&mut self, t: Thing) {
        match t {
            t @ Thing::Dock(_) => match self.window_of(&t) {
                Some(h) => self.leave(Some(h), true),
                None => self.open(t),
            },
            t @ Thing::App(_) => {
                let running = self.map.world.specs().find(|s| s.thing == t).and_then(|s| match s.body {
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
        if let Thing::File(ref p) = t {
            if self.map.cfg.inline_photo_viewer && crate::data::files::is_viewable_photo(p) {
                self.map.photo.open_path(p);
                self.moving = true;
                return;
            }
        }
        let name = self.map.world.specs().find(|s| s.thing == t).map(|s| s.title.clone());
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

    fn pick_pin(&mut self, group: Option<String>, is_dir: bool) {
        if self.mode == Mode::Shown {
            self.go_back();
        }
        self.map.assets.loader.task(move || {
            let picked = if is_dir { shell::pick_folder() } else { shell::pick_file() };
            Msg::PickedPin(picked, group, is_dir)
        });
    }

    pub(super) fn move_pin_to(&mut self, t: &Thing, group: Option<&str>) {
        let target = self.map.cfg.pins.iter().find(|p| crate::ui::world::pin_thing(&p.target) == *t).map(|p| (p.title.clone(), p.target.clone()));
        let Some((title, target)) = target else { return };
        let mut cfg = self.map.cfg.clone();
        if cfg.move_pin(&target, group.map(str::to_string)) {
            self.edit(cfg);
            self.say(format!("Moved {title} to {}", crate::ui::pin_menu::group_label(group)));
        }
    }

    pub(super) fn unpin_thing(&mut self, t: &Thing) {
        if let Thing::Dock(command) = t {
            return self.run(Command::Undock { command: command.to_string() });
        }
        let mut cfg = self.map.cfg.clone();
        cfg.pins.retain(|p| crate::ui::world::pin_thing(&p.target) != *t);
        if cfg.pins.len() < self.map.cfg.pins.len() {
            self.edit(cfg);
            self.say("Unpinned. Ctrl+Z to undo");
        }
    }

    /// Commits a card dragged onto Pinned or a pin group (pins new items or moves existing pins).
    pub(super) fn finish_card_drop(&mut self) {
        let Some((mut pin, from_group, dest)) = self.map.finish_card_drag() else { return };
        let dest_opt = dest.as_deref().map(str::to_string);
        if from_group.is_some() {
            let mut cfg = self.map.cfg.clone();
            if cfg.move_pin(&pin.target, dest_opt) {
                let name = pin.title;
                self.edit(cfg);
                self.say(format!("Moved {name} to {}", crate::ui::pin_menu::group_label(dest.as_deref())));
            }
        } else {
            pin.group = dest_opt;
            self.run(Command::Pin { pin });
        }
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
