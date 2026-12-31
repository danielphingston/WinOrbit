//! Keyboard input: shortcuts, moving the highlight, and typing into the search.
use orbit_core::{typed, Command, View};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::sound::STEP;
use super::Host;
use crate::data::sound::Ask;
use crate::ui::hud::Action;
use crate::ui::widgets::{self, WidgetKey};
use crate::ui::world::Thing;
use crate::ui::{palette, places};

impl Host {
    pub(super) fn key(&mut self, k: VIRTUAL_KEY) {
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        self.dirty = true;
        if self.map.photo.open {
            return self.photo_key(k);
        }
        if ctrl {
            self.ctrl_key(k);
        } else if self.map.menu.open {
            self.menu_key(k);
        } else if self.map.palette.open {
            self.palette_key(k);
        } else if self.map.widget_focus.is_some() {
            self.widget_key(k);
        } else {
            self.map_key(k);
        }
    }

    fn photo_key(&mut self, k: VIRTUAL_KEY) {
        self.moving = true;
        match k {
            VK_ESCAPE | VK_BACK => self.map.photo.close(),
            VK_LEFT | VK_PRIOR => { self.map.photo.step(-1, self.map.vp.w); }
            VK_RIGHT | VK_NEXT => { self.map.photo.step(1, self.map.vp.w); }
            VK_HOME => self.map.photo.jump(true),
            VK_END => self.map.photo.jump(false),
            VK_RETURN => if let Some(p) = self.map.photo.current().cloned() {
                self.map.photo.close();
                self.open_external(&p);
            },
            _ => {}
        }
    }

    fn widget_key(&mut self, k: VIRTUAL_KEY) {
        let key = match k {
            VK_RETURN => WidgetKey::Enter,
            VK_BACK => WidgetKey::Backspace,
            VK_ESCAPE => WidgetKey::Escape,
            _ => return,
        };
        let Some(id) = self.map.widget_focus.clone() else { return };
        let mut cfg = self.map.cfg.clone();
        if let Some(w) = cfg.widget_mut(&id) {
            let (changed, stay) = widgets::get(&w.kind).on_key(w, &mut self.map.widget_draft, key);
            if changed {
                self.edit(cfg);
            }
            if !stay {
                self.map.widget_focus = None;
            }
        }
    }

    fn ctrl_key(&mut self, k: VIRTUAL_KEY) {
        match k {
            VK_K => self.act(Action::Search),
            VK_P => {
                self.map.palette.open_with("pin ");
                self.map.search();
            }
            VK_V => {
                if let Some(t) = clipboard_text() {
                    self.map.palette.open = true;
                    self.map.palette.text.push_str(t.lines().next().unwrap_or("").trim());
                    self.map.search();
                }
            }
            VK_E => self.act(Action::Open(Thing::Link(places::file_explorer()))),
            VK_I => self.act(Action::Open(Thing::Link(places::settings()))),
            VK_D => {
                if let Some(pin) = self.hovered().and_then(|s| palette::pin_of(&s, &self.map.src.apps)) {
                    self.run(Command::Pin { pin });
                }
            }
            VK_Z => self.run(Command::Undo),
            VK_Y => self.run(Command::Redo),
            VK_Q => self.quit = true,
            VK_HOME | VK_END if !self.map.menu.open && !self.map.palette.open => {
                self.reading_key(k, true);
            }
            _ => {}
        }
    }

    fn menu_key(&mut self, k: VIRTUAL_KEY) {
        self.moving = true;
        let menu = &mut self.map.menu;
        if menu.on_level() && matches!(k, VK_LEFT | VK_RIGHT) {
            return self.sound(Ask::Change(if k == VK_RIGHT { STEP } else { -STEP }));
        }
        match k {
            VK_UP => menu.step(-1),
            VK_DOWN | VK_TAB => menu.step(1),
            VK_LEFT => {
                menu.back();
            }
            VK_ESCAPE | VK_BACK => menu.open = menu.back(),
            VK_RETURN | VK_RIGHT => {
                if let Some(a) = menu.enter() {
                    self.act(a);
                }
            }
            _ => {}
        }
    }

    fn palette_key(&mut self, k: VIRTUAL_KEY) {
        match k {
            VK_ESCAPE => {
                self.map.palette.close();
                self.map.search();
            }
            VK_UP => self.move_selection(-1),
            VK_DOWN => self.move_selection(1),
            VK_TAB => {
                // Show it on the map instead of opening it.
                let at = self.map.palette.found.get(self.map.palette.sel).and_then(|f| f.at.clone());
                if let Some(t) = at {
                    self.map.palette.close();
                    self.map.search();
                    self.map.fly_to(&t);
                    self.map.hover = Some(t);
                }
            }
            VK_RETURN => {
                if let Some(f) = self.map.palette.found.get(self.map.palette.sel) {
                    let act = f.act.clone();
                    self.act(act);
                }
            }
            _ => {}
        }
    }

    /// Keys that scroll a text file while it fills most of the view.
    fn reading_key(&mut self, k: VIRTUAL_KEY, ctrl: bool) -> bool {
        let Some(path) = self.map.open_text() else { return false };
        let reader = &mut self.map.assets.reader;
        match k {
            VK_HOME if ctrl => reader.jump(&path, 0.0),
            VK_END => reader.jump(&path, 1.0),
            VK_PRIOR => reader.scroll_pages(&path, -1.0),
            VK_NEXT => reader.scroll_pages(&path, 1.0),
            VK_UP => {
                reader.scroll(&path, -3.0);
            }
            VK_DOWN => {
                reader.scroll(&path, 3.0);
            }
            _ => return false,
        }
        self.moving = true;
        true
    }

    fn map_key(&mut self, k: VIRTUAL_KEY) {
        if self.reading_key(k, false) {
            return;
        }
        match k {
            VK_ESCAPE if self.map.holding() => {
                self.map.drop_block(false);
                self.press = None;
            }
            VK_ESCAPE if self.map.tray_popup.open => self.map.tray_popup.close(),
            VK_ESCAPE if self.map.dragging_card() => {
                self.map.cancel_card_drag();
                self.press = None;
            }
            VK_ESCAPE | VK_BACK => {
                if !self.map.up() && k == VK_ESCAPE {
                    self.go_back();
                }
            }
            VK_HOME => self.map.cam.fly_home(),
            VK_PRIOR => self.map.neighbour(-1),
            VK_NEXT => self.map.neighbour(1),
            VK_LEFT => self.step_focus(-1.0, 0.0),
            VK_RIGHT => self.step_focus(1.0, 0.0),
            VK_UP => self.step_focus(0.0, -1.0),
            VK_DOWN => self.step_focus(0.0, 1.0),
            VK_RETURN => {
                if let Some(t) = self.map.hover.clone() {
                    // Enter goes to it; Enter again, once there, opens it.
                    let big = self.map.focus_fills();
                    self.act(if big { Action::Open(t) } else { Action::Primary(t) });
                }
            }
            VK_DELETE => self.unpin_hovered(),
            VK_TAB => {
                let i = self.map.themes.iter().position(|t| t.id == self.map.cfg.theme).unwrap_or(0);
                let id = self.map.themes[(i + 1) % self.map.themes.len()].id.clone();
                self.run(Command::Theme { id });
            }
            VK_F12 => {
                self.map.stats = if self.map.stats.is_some() { None } else { Some((0.0, 0.0, 0.0)) };
            }
            _ => {}
        }
        self.moving = true;
    }

    pub(super) fn move_selection(&mut self, d: i32) {
        let p = &mut self.map.palette;
        if !p.found.is_empty() {
            p.sel = (p.sel as i32 + d).rem_euclid(p.found.len() as i32) as usize;
            self.dirty = true;
        }
    }

    /// Moves the highlight. The resting mouse does not take it back.
    fn step_focus(&mut self, dx: f64, dy: f64) {
        self.pad.driving = true;
        self.map.step_focus(dx, dy);
    }

    pub(super) fn char(&mut self, c: u16) {
        let Some(ch) = typed::character(&mut self.high_half, c) else { return };
        self.dirty = true;
        if self.map.photo.open {
            return;
        }
        if let Some(id) = self.map.widget_focus.clone() {
            if !ch.is_control() {
                let mut cfg = self.map.cfg.clone();
                if let Some(w) = cfg.widget_mut(&id) {
                    if widgets::get(&w.kind).on_char(w, &mut self.map.widget_draft, ch) {
                        self.edit(cfg);
                    }
                }
            }
            return;
        }
        if self.map.menu.open {
            // Typing goes on to the search; Enter, Esc and Backspace were for the menu.
            if ch.is_control() || ch == ' ' {
                return;
            }
            self.map.menu.open = false;
        }
        let p = &mut self.map.palette;
        match ch {
            '\u{8}' if p.open => {
                if p.text.pop().is_none() {
                    p.close();
                }
            }
            '1'..='3' if !p.open => {
                let view = View::ALL[ch as usize - '1' as usize];
                return self.run(Command::View { view });
            }
            c if c.is_control() || (!p.open && c == ' ') => return,
            c => {
                p.open = true;
                p.text.push(c);
                p.sel = 0;
            }
        }
        self.map.search();
    }
}

fn clipboard_text() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            let p = GlobalLock(h) as *const u16;
            let s = (!p.is_null()).then(|| PCWSTR(p).to_string().unwrap_or_default());
            let _ = GlobalUnlock(h);
            s
        });
        let _ = CloseClipboard();
        text
    }
}
