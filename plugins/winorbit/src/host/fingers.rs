//! What a finger holds and carries, when it needs a keyboard, and the size of the controls for it or for the mouse.
use orbit_core::{Command, Input, WheelMode, V2};

use super::{Host, Mode};
use crate::store;
use crate::sys::touch;
use crate::ui::world::Thing;

/// Less zoom than this over a whole pinch was not meant.
const MEANT: f64 = 0.04;

/// What a held finger carries away when it moves on.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Lift {
    #[default]
    Nothing,
    /// The block at this point, or the card there.
    Block(V2),
    Card(V2),
    Window(isize, V2),
}

impl Host {
    /// Gives the controls their size: for fingers, for the mouse, or none of both if only the setting changed.
    pub(super) fn size_controls(&mut self, fingers: Option<bool>) {
        let to = match (self.map.cfg.input, fingers) {
            (Input::Touch, _) => true,
            (Input::Mouse, _) => false,
            // Nothing changes its size under the finger or the pointer.
            (Input::Auto, Some(on)) if !self.map.menu.open && !self.map.palette.open => on,
            (Input::Auto, _) => return,
        };
        self.moving |= std::mem::replace(&mut self.map.touch, to) != to;
    }

    /// The settings that are about fingers.
    pub(super) fn touch_setting(&mut self, cmd: Command) {
        match cmd {
            Command::Input { input } => {
                self.change(|cfg| cfg.input = input);
                self.say(format!("Size of the controls: {}", input.label().to_lowercase()));
            }
            Command::HomeHandle { on } => {
                self.change(|cfg| cfg.home_handle = on);
                self.say(if on { "Pull up the bar at the bottom to come home" } else { "No bar at the bottom of other programs" });
            }
            Command::TouchKeyboard { on } => self.change(|cfg| cfg.touch_keyboard = on),
            Command::Guide => {
                (self.map.guide, self.map.menu.open) = (true, false);
                self.map.palette.close();
                self.map.search();
            }
            _ => {}
        }
    }

    /// Shows what fingers can do after the first touch, once there is nothing else going on.
    pub(super) fn offer_guide(&mut self) {
        let m = &self.map;
        let busy = m.photo.open || m.palette.open || m.menu.open || m.tray_popup.open || m.widget_focus.is_some() || m.cam.in_flight();
        if !m.cfg.guide_seen && m.cfg.input != Input::Mouse && self.mode == Mode::Shown && m.at_home() && !busy {
            (self.map.guide, self.moving) = (true, true);
        }
    }

    pub(super) fn close_guide(&mut self) {
        (self.map.guide, self.moving) = (false, true);
        if !self.map.cfg.guide_seen {
            // Undoing something must not bring it back.
            let old = self.undo.iter_mut().chain(&mut self.redo);
            old.chain([&mut self.map.cfg]).for_each(|cfg| cfg.guide_seen = true);
            self.save_error = store::save(&self.map.cfg).err();
        }
    }

    /// The mouse has moved. One that only rests is reported as well, and does not count.
    pub(super) fn mouse_seen(&mut self, p: V2) {
        let from = *self.touch.mouse.get_or_insert(p);
        if !self.map.touch || from.dist(p) > 8.0 * self.map.s {
            self.touch.mouse = Some(p);
            self.size_controls(Some(false));
        }
    }

    /// The button on the side of the mouse: one level out, but it never closes the map.
    pub(super) fn back_button(&mut self) {
        self.moving = true;
        if self.map.palette.open {
            self.map.palette.close();
            self.map.search();
        } else if std::mem::take(&mut self.map.menu.open) {
        } else if self.map.photo.open {
            self.map.back_from_photo();
        } else if !self.map.at_home() {
            self.map.up();
        }
    }

    /// What the finger that begins to hold this point would carry.
    pub(super) fn liftable(&self, p: V2) -> Lift {
        if self.map.photo.open || self.map.palette.open || self.map.guide || self.map.over_hud(p) {
            return Lift::Nothing;
        }
        let on = self.map.hit(p).and_then(|h| h.thing.clone());
        match on {
            None | Some(Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)) if self.map.block(p).is_some() => Lift::Block(p),
            None | Some(Thing::Hub | Thing::Cluster(_) | Thing::Shelf(_)) => Lift::Nothing,
            Some(t) => self.window_of(&t).map_or(Lift::Card(p), |h| Lift::Window(h, p)),
        }
    }

    /// The finger moves on with it. False if it cannot be carried.
    pub(super) fn carry_off(&mut self, what: Lift, at: V2) -> bool {
        self.map.menu.open = false;
        match what {
            Lift::Nothing => false,
            Lift::Block(from) => self.map.lift(from),
            Lift::Card(from) => self.map.begin_card_drag(from),
            Lift::Window(h, from) => {
                self.map.begin_card_drag(from);
                self.map.split = Some((h, at));
                true
            }
        }
    }

    pub(super) fn carry_on(&mut self, from: V2, at: V2) {
        if self.map.holding() {
            self.map.carry(V2 { x: at.x - from.x, y: at.y - from.y }, true);
        }
        self.map.move_card_drag(at);
        if let Some(s) = &mut self.map.split {
            s.1 = at;
        }
    }

    pub(super) fn put_down(&mut self) {
        if self.map.holding() {
            if let Some(cfg) = self.map.drop_block(true) {
                self.edit(cfg);
            }
        }
        let side = self.map.split_side();
        if let (Some((h, _)), Some(side)) = (self.map.split.take(), side) {
            self.map.cancel_card_drag();
            return self.split(h, side);
        }
        self.finish_card_drop();
    }

    /// Two fingers have let go: the map glides on to the nearest view, as after the wheel.
    pub(super) fn pinched(&mut self, at: V2, k: f64) {
        self.mouse = at;
        if (k - 1.0).abs() >= MEANT && self.mode == Mode::Shown && self.map.cfg.wheel_mode != WheelMode::Free {
            self.map.settle_view(at, k > 1.0);
        }
    }

    /// Whether there is something to type in.
    fn types(&self) -> bool {
        self.map.palette.open || self.map.widget_focus.is_some() || self.map.photo.asks()
    }

    /// Brings up the keyboard on the screen after a tap on something to type in, unless there is a real one.
    pub(super) fn ask_keyboard(&mut self) {
        let types = self.types();
        if types && self.mode == Mode::Shown && self.map.cfg.touch_keyboard && touch::is_tablet() {
            self.touch.keyboard = true;
            self.keyboard(true);
        }
    }

    /// It goes when there is nothing left to type in.
    pub(super) fn drop_keyboard(&mut self) {
        let types = self.mode == Mode::Shown && self.types();
        if self.touch.keyboard && !types {
            self.touch.keyboard = false;
            self.keyboard(false);
        }
    }

    fn keyboard(&self, on: bool) {
        if let Err(e) = touch::keyboard(self.hwnd, on) {
            store::log(&format!("touch keyboard: {e}"));
        }
    }
}
