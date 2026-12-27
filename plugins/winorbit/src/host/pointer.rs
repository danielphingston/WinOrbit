//! Mouse input: clicking, dragging, scrolling, and the shape of the pointer.
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use orbit_core::layout::Grip;
use orbit_core::{AltTabStyle, WheelMode, R, V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::window::POINTER;
use super::Host;
use crate::data::sound::Ask;
use crate::ui::hud::Action;
use crate::ui::world::Thing;

pub(super) struct Press {
    at: V2,
    last: V2,
    when: Instant,
    dragging: bool,
    on_hud: bool,
}

impl Host {
    /// Shows what dragging here would do.
    fn point(&mut self, p: V2) {
        let shape = match self.map.grip(p) {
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
        self.mouse = p;
        if self.slide(p) {
            return;
        }
        if self.map.drag_bar(p) {
            self.dirty = true;
            return;
        }
        self.point(p);
        if let Some(pr) = &mut self.press {
            if !pr.dragging && !pr.on_hud && p.dist(pr.at) > 5.0 * self.map.s {
                pr.dragging = true;
                self.map.take(pr.at);
            }
            if pr.dragging && self.map.holding() {
                let snap = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                self.map.carry(V2 { x: p.x - pr.at.x, y: p.y - pr.at.y }, snap);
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
        if self.map.menu.open && !self.map.over_menu(at) {
            // A click elsewhere only closes it.
            self.map.menu.open = false;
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
        self.press = Some(Press { at, last: at, when: Instant::now(), dragging: false, on_hud });
    }

    pub(super) fn mouse_up(&mut self, p: V2) {
        unsafe {
            let _ = ReleaseCapture();
        }
        self.map.slide = None;
        self.map.bar = None;
        let Some(pr) = self.press.take() else { return };
        if self.map.holding() {
            if let Some(cfg) = self.map.drop_block(true) {
                self.edit(cfg);
            }
            self.moving = true;
            return;
        }
        if pr.dragging {
            self.map.cam.end_drag(pr.when.elapsed().as_secs_f64());
            self.moving = true;
            return;
        }
        let Some((act, thing, rect)) = self.map.hit(p).map(|h| (h.act.clone(), h.thing.clone(), h.rect)) else { return };
        // These already open on a single click; a double-click must not open them twice.
        let opens = |t: &Thing| matches!(t, Thing::App(_) | Thing::Link(_) | Thing::Dock(_) | Thing::Window(_));
        self.last_click = thing.filter(|t| !opens(t)).map(|t| (t, self.map.now));
        match act {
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
        } else if pr.dragging {
            self.map.cam.end_drag(pr.when.elapsed().as_secs_f64());
        }
        self.moving = true;
    }

    pub(super) fn double_click(&mut self) {
        // The first click already started flying, so the cursor may be over something
        // else by now. The double-click still means the thing that was clicked.
        let recent = self.last_click.take().filter(|c| self.map.now - c.1 < 0.6);
        if let Some((t, _)) = recent {
            self.act(Action::Open(t));
        }
    }

    pub(super) fn right_click(&mut self, p: V2) {
        self.moving = true;
        if std::mem::take(&mut self.map.menu.open) && self.map.over_hud(p) {
            return;
        }
        if self.item_menu(p) {
            return;
        }
        if !self.map.up() {
            self.leave(self.came_from, true);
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

    /// Over a text file that fills most of the view the wheel scrolls it. A turn that began as
    /// zooming goes on zooming, and one that reaches the end of the text does not start to.
    pub(super) fn wheel_reads(&mut self, notches: f64) -> bool {
        if self.map.palette.open || self.map.menu.open {
            return false;
        }
        let was = self.reading.1 && !self.fresh;
        let read = (self.fresh || was) && self.map.scroll_text(self.mouse, -notches * 3.0) || was;
        self.reading.1 = read;
        if read {
            self.settle = None;
            self.moving = true;
            if !std::mem::replace(&mut self.told, true) {
                self.say("Ctrl + wheel zooms, Esc goes back");
            }
        }
        read
    }

    pub(super) fn wheel(&mut self, notches: f64, sideways: bool) {
        if self.map.palette.open {
            return self.move_selection(if notches > 0.0 { -1 } else { 1 });
        }
        if sideways {
            self.map.neighbour(if notches > 0.0 { -1 } else { 1 });
            self.moving = true;
            return;
        }
        if self.map.menu.open {
            if self.map.over_menu(self.mouse) {
                return;
            }
            self.map.menu.open = false;
        }
        let now = Instant::now();
        let inward = notches > 0.0;
        if inward && self.fresh && self.open_filling(self.mouse) {
            return;
        }
        let free = self.map.cfg.wheel_mode == WheelMode::Free;
        let at = if free { self.mouse } else { self.map.aimed(self.mouse) };
        match self.map.cfg.wheel_mode {
            WheelMode::Free => {}
            WheelMode::Settle => self.settle = Some((now + std::time::Duration::from_millis(170), inward)),
            WheelMode::Step => {
                // Touchpads send many small movements, which add up to one step.
                let (sum, last) = self.wheel;
                let fresh = last.elapsed().as_millis() > 350 || (sum > 0.0) != inward;
                let sum = if fresh { notches } else { sum + notches };
                self.wheel = (sum, now);
                if sum.abs() < 0.99 {
                    return;
                }
                self.wheel.0 = 0.0;
                self.moving = true;
                if !self.map.step_view(at, inward) && inward {
                    self.enter_window_at(at, 0.4);
                }
                return;
            }
        }
        self.map.limit_zoom(at);
        self.map.cam.wheel(notches * 0.34 * self.map.cfg.wheel_zoom, at);
        self.moving = true;
        // Zooming into a window far enough enters it.
        if inward {
            self.enter_window_at(at, 0.72);
        }
    }

    /// Opens the app, game, place or file at this point if the view has already closed in on
    /// it. The wheel has to pause first, so that zooming in fast never launches anything.
    pub(super) fn open_filling(&mut self, p: V2) -> bool {
        if !self.map.cfg.scroll_opens || self.map.cam.in_flight() || self.map.over_hud(p) {
            return false;
        }
        let Some(t) = self.map.filling(p) else { return false };
        self.settle = None;
        self.wheel.0 = 0.0;
        // Primary goes to an app that is already running.
        self.act(if matches!(t, Thing::App(_)) { Action::Primary(t) } else { Action::Open(t) });
        true
    }

    /// Enters the window whose preview is at this point if it covers this much of the view.
    pub(super) fn enter_window_at(&mut self, p: V2, cover: f64) {
        let Some(h) = self.map.hits.iter().rev().find(|h| h.rect.contains(p)) else { return };
        let Some(t) = h.thing.clone() else { return };
        // A workspace is entered as a whole, by the window at this point or else the topmost one.
        let r = self.map.world.picture_of(&t).map_or(h.rect, |r| self.map.cam.to_screen(r));
        if r.w > self.map.vp.w * cover {
            if let Some(w) = self.window_of(&t).or(self.map.world.front_of(&t)) {
                self.leave_by(Some(w), true, AltTabStyle::Fly, matches!(t, Thing::Dock(_)));
            }
        }
    }
}
