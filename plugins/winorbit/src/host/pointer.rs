//! Mouse input: clicking, dragging, scrolling, and the shape of the pointer.
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use orbit_core::layout::Grip;
use orbit_core::{R, V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::window::POINTER;
use super::Host;
use crate::data::sound::Ask;
use crate::ui::hud::Action;
use crate::ui::widgets::WidgetAct;
use crate::ui::world::Thing;

pub(super) struct Press {
    at: V2,
    last: V2,
    when: Instant,
    dragging: bool,
    on_hud: bool,
    just_unfocused: bool,
}

impl Host {
    /// Shows what dragging or clicking here would do.
    fn point(&mut self, p: V2) {
        let shape = match self.map.grip(p) {
            None if self.map.over_button(p) => IDC_HAND,
            None => IDC_ARROW,
            Some(Grip::Move) => IDC_SIZEALL,
            Some(Grip::Edge(0, _)) => IDC_SIZENS,
            Some(Grip::Edge(_, 0)) => IDC_SIZEWE,
            Some(Grip::Edge(x, y)) => if x == y { IDC_SIZENWSE } else { IDC_SIZENESW },
        };
        unsafe {
            let c = LoadCursorW(None, shape).unwrap_or_default();
            if POINTER.swap(c.0 as isize, Relaxed) != c.0 as isize {
                SetCursor(c);
            }
        }
    }

    pub(super) fn mouse_move(&mut self, p: V2) {
        // Windows also reports a mouse that rests. Keys or a controller in use then keep the highlight.
        if self.pad.driving && self.press.is_none() && p.dist(self.mouse) < 4.0 * self.map.s {
            return;
        }
        self.pad.driving = false;
        let prev_btn = self.map.over_button(self.mouse);
        self.mouse = p;
        self.map.pointer = p;
        if self.slide(p) {
            return;
        }
        if self.map.drag_bar(p) {
            self.dirty = true;
            return;
        }
        self.point(p);
        if self.map.photo.open {
            if let Some(pr) = &mut self.press {
                if !pr.dragging && p.dist(pr.at) > 6.0 * self.map.s {
                    (pr.dragging, self.map.photo_dragging) = (true, true);
                    self.map.grab_photo(pr.at);
                }
                if pr.dragging {
                    let dt = pr.when.elapsed().as_secs_f64();
                    self.map.drag_photo(p, V2 { x: p.x - pr.last.x, y: p.y - pr.last.y }, dt);
                    (pr.last, pr.when, self.moving) = (p, Instant::now(), true);
                    return;
                }
            }
            if self.map.menu.open {
                self.moving |= self.map.point_menu(p);
            }
            self.map.photo.wake();
            self.dirty = true;
            return;
        }
        if prev_btn || self.map.over_button(p) {
            self.dirty = true;
        }
        if let Some(pr) = &mut self.press {
            if !pr.dragging && !pr.on_hud && p.dist(pr.at) > 5.0 * self.map.s {
                pr.dragging = true;
                if !self.map.take(pr.at) {
                    self.map.begin_card_drag(pr.at);
                }
            }
            if pr.dragging && self.map.holding() {
                let snap = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                self.map.carry(V2 { x: p.x - pr.at.x, y: p.y - pr.at.y }, snap);
                self.moving = true;
                return;
            }
            if pr.dragging && self.map.dragging_card() {
                self.map.move_card_drag(p);
                self.moving = true;
                return;
            }
            if pr.dragging {
                let dt = pr.when.elapsed().as_secs_f64();
                self.map.cam.drag(p.x - pr.last.x, p.y - pr.last.y, dt);
                (pr.last, pr.when) = (p, Instant::now());
                self.moving = true;
                return;
            }
        }
        if self.map.menu.open {
            // Resting on a row opens its submenu a moment later.
            self.moving |= self.map.point_menu(p);
            return;
        }
        let (over, r) = self.map.hit(p).map_or((None, R::default()), |h| (h.thing.clone(), h.rect));
        self.dirty |= over != self.map.hover;
        self.map.pick(over, self.map.cam.to_world(r));
    }

    pub(super) fn mouse_down(&mut self, at: V2) {
        self.pad.driving = false;
        self.map.pointer = at;
        let just_unfocused = self.map.widget_focus.is_some()
            && !matches!(self.map.hit(at).map(|h| &h.act), Some(Action::Widget(WidgetAct::Focus(_))));
        if just_unfocused {
            self.map.widget_focus = None;
            self.map.widget_draft.clear();
            self.dirty = true;
        }
        if self.map.menu.open && !self.map.over_menu(at) {
            // A click elsewhere only closes it.
            self.map.menu.open = false;
            self.moving = true;
            return;
        }
        if self.map.tray_popup.open && !self.map.over_tray_popup(at) {
            self.map.tray_popup.close();
            self.moving = true;
            return;
        }
        unsafe { SetCapture(self.hwnd) };
        self.settle = None;
        if self.map.grab_level(at) {
            self.slide(at);
            return;
        }
        if self.map.grab_bar(at) {
            self.dirty = true;
            return;
        }
        let on_hud = self.map.over_hud(at);
        self.press = Some(Press { at, last: at, when: Instant::now(), dragging: false, on_hud, just_unfocused });
    }

    pub(super) fn mouse_up(&mut self, p: V2) {
        unsafe {
            let _ = ReleaseCapture();
        }
        self.map.slide = None;
        self.map.bar = None;
        let Some(pr) = self.press.take() else { return };
        if std::mem::take(&mut self.map.photo_dragging) {
            self.map.drop_photo(pr.when.elapsed().as_secs_f64());
            self.moving = true;
            return;
        }
        if self.map.holding() {
            if let Some(cfg) = self.map.drop_block(true) {
                self.edit(cfg);
            }
            self.moving = true;
            return;
        }
        if self.map.dragging_card() {
            self.finish_card_drop();
            self.moving = true;
            return;
        }
        if pr.dragging {
            self.map.cam.end_drag(pr.when.elapsed().as_secs_f64());
            self.moving = true;
            return;
        }
        if pr.just_unfocused && self.map.hit(p).is_none() {
            return;
        }
        self.click_at(p);
    }

    /// Click or touch tap at `p`: switches to another group or zooms out when clicking outside the current group.
    pub(super) fn click_at(&mut self, p: V2) {
        if self.map.tap_leads_out(p) {
            self.last_click = None; // a quick second tap must not lead back in
            self.map.up();
            self.moving = true;
            return;
        }
        if let Some((t, r)) = self.map.other_group_at(p).or_else(|| self.map.folder_around(p)) {
            self.last_click = None; // a second tap may already mean something in there
            self.map.fly_to_rect(&t, r);
            self.moving = true;
            return;
        }
        let Some((act, thing, rect)) = self.map.hit(p).map(|h| (h.act.clone(), h.thing.clone(), h.rect)) else {
            if !self.map.at_home() {
                self.map.up();
                self.moving = true;
            }
            return;
        };
        // These already open on a single click; a double-click must not open them twice.
        let opens = |t: &Thing| matches!(t, Thing::App(_) | Thing::Link(_) | Thing::Dock(_) | Thing::Window(_));
        self.last_click = thing.filter(|t| !opens(t)).map(|t| (t, self.map.now));
        match act {
            // What can be looked at right here needs no second click.
            Action::Primary(Thing::File(path)) if self.view_instead(&path) => self.last_click = None,
            // Go to the very card that was clicked: a game can be on several shelves.
            Action::Primary(t) if !opens(&t) => {
                self.map.fly_to_rect(&t, self.map.cam.to_world(rect));
                self.moving = true;
            }
            act => self.act(act),
        }
    }

    /// Another window took the mouse, so the release of a drag will never arrive.
    pub(super) fn capture_lost(&mut self) {
        // Our own release is reported too, and by the time that is handled a new press may
        // already hold the mouse again.
        if unsafe { GetCapture() } == self.hwnd {
            return;
        }
        (self.map.bar, self.map.slide) = (None, None);
        let Some(pr) = self.press.take() else { return };
        if self.map.holding() {
            self.map.drop_block(false); // put back, as Esc does
        } else if std::mem::take(&mut self.map.photo_dragging) {
            self.map.drop_photo(1.0);
        } else if self.map.dragging_card() {
            self.map.cancel_card_drag();
        } else if pr.dragging {
            self.map.cam.end_drag(pr.when.elapsed().as_secs_f64());
        }
        self.moving = true;
    }

    pub(super) fn double_click(&mut self) {
        if self.map.photo.open {
            return self.photo_double(self.mouse, false);
        }
        // The first click already started flying, so the cursor may be over something
        // else by now. The double-click still means the thing that was clicked.
        let recent = self.last_click.take().filter(|c| self.map.now - c.1 < 0.6);
        if let Some((t, _)) = recent {
            self.act(Action::Open(t));
        }
    }

    pub(super) fn right_click(&mut self, p: V2) {
        self.moving = true;
        if self.map.guide {
            return;
        }
        if self.map.photo.open {
            return self.photo_menu(p);
        }
        if self.map.tray_popup.open {
            if let Some(Action::Tray(crate::ui::tray_popup::TrayAct::Click(hwnd, uid))) = self.map.hit(p).map(|h| h.act.clone()) {
                let pos = self.on_screen(Some(p)).unwrap_or((0, 0));
                self.map.tray_popup.close();
                crate::sys::tray_host::click(hwnd, uid, false, pos);
            } else {
                self.map.tray_popup.close();
            }
            return;
        }
        if std::mem::take(&mut self.map.menu.open) && self.map.over_hud(p) {
            return;
        }
        if self.item_menu(p) {
            return;
        }
        if !self.map.up() {
            self.go_back();
        }
        self.moving = true;
    }

    pub(super) fn middle_click(&mut self, p: V2) {
        if self.map.over_sound(p) {
            return self.sound(Ask::Mute);
        }
        if let Some(Thing::Window(h)) = self.map.hit(p).and_then(|h| h.thing.clone()) {
            self.act(Action::Close(h));
        }
    }
}
