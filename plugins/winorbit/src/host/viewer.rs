//! Input for the viewer, see [`crate::ui::photo_viewer`].
use orbit_core::{Command, Target, V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::Host;
use crate::data::album::{self, Kind};
use crate::data::files;
use crate::data::loader::Msg;
use crate::store;
use crate::sys::clipboard;
use crate::sys::menu::{item, Entry};
use crate::ui::hud::Action;
use crate::ui::photo_viewer::PhotoAct;
use crate::ui::world::Thing;

impl Host {
    /// Opens a file here rather than in its own program, if it is of a kind that can be read here and that is wanted.
    pub(super) fn view_instead(&mut self, path: &str) -> bool {
        let here = self.map.cfg.inline_photo_viewer && matches!(album::kind(path), Some(Kind::Photo | Kind::Pdf | Kind::Video));
        if here {
            self.map.view(path);
            self.moving = true;
        }
        here
    }

    pub(super) fn photo_act(&mut self, act: PhotoAct) {
        self.map.photo.wake();
        self.moving = true;
        let width = self.map.vp.w;
        let v = &mut self.map.photo;
        match act {
            PhotoAct::Prev => _ = v.step(-1, width),
            PhotoAct::Next => _ = v.step(1, width),
            PhotoAct::Close => v.close(),
            PhotoAct::Backdrop => self.map.back_from_photo(),
            PhotoAct::Show(i) => {
                v.jump(i);
                if v.grid {
                    v.toggle_grid();
                }
            }
            PhotoAct::Library => v.toggle_grid(),
            PhotoAct::Filter(f) => v.set_filter(f),
            PhotoAct::Star => {
                if let Some(on) = v.star() {
                    self.keep_marks();
                    self.say(if on { "Added to favourites" } else { "No longer a favourite" });
                }
            }
            PhotoAct::Copy => self.copy_photo(),
            PhotoAct::AskPage if !v.asks() => v.ask_page(),
            PhotoAct::AskPage => {}
            PhotoAct::GoToPage => self.map.answer_page(),
            PhotoAct::NoPage => v.no_page(),
            PhotoAct::Turn => {
                v.turn(1);
                self.keep_marks();
            }
            PhotoAct::Slideshow => v.play(),
            PhotoAct::Info => v.info = !v.info,
            PhotoAct::Play => self.map.toggle_film(),
            PhotoAct::Mute => self.map.mute_film(),
            PhotoAct::Seek => self.map.hold_film(self.mouse.x, true),
            PhotoAct::Body if v.current().is_some_and(|m| m.kind == Kind::Video) => self.map.toggle_film(),
            PhotoAct::Body => {}
            PhotoAct::OpenExternal => {
                if let Some(p) = v.current().map(|m| m.path.clone()) {
                    v.close();
                    self.open_external(&p);
                }
            }
        }
    }

    fn copy_photo(&mut self) {
        let Some(m) = self.map.photo.current().cloned() else { return };
        match clipboard::copy_files(self.hwnd, std::slice::from_ref(&m.path)) {
            Ok(()) => self.say("Copied. Paste it in a folder, a mail or a chat"),
            Err(e) => self.say(format!("Could not copy: {}", e.message())),
        }
    }

    fn keep_marks(&mut self) {
        if let Some(m) = self.map.photo.marks.clone() {
            self.map.assets.loader.task(move || Msg::Done(store::save_marks(&m).map(|_| String::new())));
        }
    }

    pub(super) fn photo_key(&mut self, k: VIRTUAL_KEY) {
        self.moving = true;
        self.map.photo.wake();
        let (w, h) = (self.map.vp.w, self.map.vp.h);
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        if self.map.photo.asks() {
            return match k {
                VK_ESCAPE => self.map.photo.no_page(),
                VK_BACK => self.map.photo.erase(),
                VK_RETURN => self.map.answer_page(),
                _ => {}
            };
        }
        match k {
            VK_C if ctrl => return self.copy_photo(),
            VK_Q if ctrl => {
                self.quit = true;
                return;
            }
            _ => {}
        }
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let middle = self.map.vp.center();
        let last = self.map.photo.items.len().saturating_sub(1);
        if self.map.photo.grid {
            match k {
                VK_LEFT => return self.map.step_grid(-1, 0),
                VK_RIGHT => return self.map.step_grid(1, 0),
                VK_UP => return self.map.step_grid(0, -1),
                VK_DOWN => return self.map.step_grid(0, 1),
                VK_RETURN if !self.map.photo.items.is_empty() => return self.map.photo.toggle_grid(),
                VK_HOME | VK_END => {
                    self.map.photo.jump(if k == VK_HOME { 0 } else { last });
                    return self.map.step_grid(0, 0);
                }
                _ => {}
            }
        }
        let film = self.map.photo.current().is_some_and(|m| m.kind == Kind::Video);
        match k {
            VK_SPACE if film => self.map.toggle_film(),
            VK_LEFT if film && shift => self.map.skip_film(-10.0),
            VK_RIGHT if film && shift => self.map.skip_film(10.0),
            VK_M => self.map.mute_film(),
            VK_ESCAPE | VK_BACK => self.map.back_from_photo(),
            VK_LEFT => _ = self.map.photo.step(-1, w),
            VK_RIGHT => _ = self.map.photo.step(1, w),
            VK_UP => _ = self.map.scroll_photo(h * 0.16),
            VK_DOWN => _ = self.map.scroll_photo(-h * 0.16),
            VK_PRIOR => {
                if !self.map.scroll_photo(h * 0.82) {
                    self.map.photo.step(-1, w);
                }
            }
            VK_NEXT => {
                if !self.map.scroll_photo(-h * 0.82) {
                    self.map.photo.step(1, w);
                }
            }
            VK_HOME => self.map.photo.jump(0),
            VK_END => self.map.photo.jump(last),
            VK_RETURN => self.photo_act(PhotoAct::OpenExternal),
            VK_SPACE => self.photo_act(PhotoAct::Slideshow),
            VK_F => self.photo_act(PhotoAct::Star),
            VK_G => self.photo_act(PhotoAct::Library),
            VK_I => self.photo_act(PhotoAct::Info),
            VK_R => {
                self.map.photo.turn(if shift { -1 } else { 1 });
                self.keep_marks();
            }
            VK_OEM_PLUS | VK_ADD => _ = self.map.zoom_photo(1.5, middle),
            VK_OEM_MINUS | VK_SUBTRACT => _ = self.map.zoom_photo(1.0 / 1.5, middle),
            VK_0 | VK_NUMPAD0 => self.map.photo.stage.reset(),
            _ => {}
        }
    }

    /// The wheel zooms a picture where the pointer is, as it does on the map, and out of it leads back. It scrolls
    /// documents and the grid, and goes on to the next file over the film strip.
    pub(super) fn photo_wheel(&mut self, notches: f64, sideways: bool) {
        self.moving = true;
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        if sideways || self.map.over_strip(self.mouse) {
            // Touchpads send many small movements.
            let (sum, last) = self.wheel;
            let sum = if last.elapsed().as_millis() > 350 { notches } else { sum + notches };
            self.wheel = (sum % 1.0, std::time::Instant::now());
            if sum.abs() >= 0.99 {
                self.map.photo.wake();
                self.map.photo.step(if sum > 0.0 { -1 } else { 1 }, self.map.vp.w);
            }
            return;
        }
        if self.map.photo.asks() {
            return;
        }
        if !ctrl && self.map.scroll_photo(notches * 130.0 * self.map.s) {
            return;
        }
        let further = self.map.zoom_photo(1.28f64.powf(notches), self.mouse);
        if !further && self.fresh && !ctrl {
            self.map.back_from_photo();
        }
    }

    /// A tap shows or hides the controls. With the mouse they come by themselves.
    pub(super) fn photo_tap(&mut self, p: V2) {
        self.moving = true;
        match self.map.hit(p).map(|h| h.act.clone()) {
            Some(Action::Photo(PhotoAct::Body | PhotoAct::Backdrop)) if !self.map.photo.grid => self.map.photo.toggle_controls(),
            Some(act) => self.act(act),
            None => {}
        }
    }

    pub(super) fn photo_double(&mut self, p: V2, finger: bool) {
        self.moving = true;
        if self.map.photo.changing() {
            return; // the first click opened it
        }
        match self.map.hit(p).map(|h| h.act.clone()) {
            Some(Action::Photo(PhotoAct::Body)) if !self.map.photo.grid => {
                if finger {
                    self.map.photo.toggle_controls(); // back to what the first tap found
                }
                if self.map.photo.current().is_some_and(|m| m.kind == Kind::Video) {
                    // The first click changed whether it plays.
                    if !finger {
                        self.map.toggle_film();
                    }
                    self.map.photo.toggle_controls();
                }
                self.map.toggle_photo_zoom(p);
            }
            Some(Action::Photo(PhotoAct::Backdrop)) => {}
            // Clicking fast on a button is as good as clicking slowly.
            Some(act) => self.act(act),
            None => {}
        }
    }

    /// What else can be done with the file in front, or with the one in the grid at this point.
    pub(super) fn photo_menu(&mut self, p: V2) {
        self.moving = true;
        self.map.photo.pause();
        if self.map.photo.asks() {
            return;
        }
        if self.map.photo.grid {
            let Some(Action::Photo(PhotoAct::Show(i))) = self.map.hit(p).map(|h| h.act.clone()) else { return };
            self.map.photo.jump(i);
        }
        let Some(m) = self.map.photo.current().cloned() else { return };
        let act = |label: &str, act| item(label, Action::Photo(act));
        let star = self.map.photo.marks.as_ref().is_some_and(|k| k.of(&m.path).star);
        let folder = Target::Open { command: "explorer.exe".into(), args: vec!["/select,".into(), m.path.to_string()] };
        let mut rows = vec![
            act("Open in its app", PhotoAct::OpenExternal),
            item("Show in File Explorer", Action::Open(Thing::Link(folder))),
            act("Copy", PhotoAct::Copy),
            Entry::Line,
            Entry::Item("Favourite".into(), star, Action::Photo(PhotoAct::Star)),
        ];
        if m.kind == Kind::Photo {
            rows.push(act("Turn, only here", PhotoAct::Turn));
        }
        if !self.map.photo.grid {
            rows.push(Entry::Item("About this file".into(), self.map.photo.info, Action::Photo(PhotoAct::Info)));
            rows.push(act("All files", PhotoAct::Library));
        }
        if files::is_picture(&m.path) {
            rows.push(Entry::Line);
            rows.push(item("Set as wallpaper of home", Action::Run(Command::Wallpaper { path: Some(m.path.to_string()) })));
            rows.push(item("Set as Windows wallpaper", Action::WindowsWallpaper(m.path.clone())));
        }
        self.map.menu.open(p, false, rows);
    }
}
