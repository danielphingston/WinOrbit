//! Steering the map with a game controller.
use orbit_core::{WheelMode, R, V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::{Host, Mode};
use crate::sys::pad;
use crate::ui::hud::Action;
use crate::ui::world::Thing;

#[derive(Default)]
pub(super) struct Driver {
    /// The controller was used last, so the resting mouse does not take the highlight back.
    pub(super) driving: bool,
    /// The user has been told what the buttons do.
    told: bool,
    /// The right stick moves the map.
    panning: bool,
    /// A trigger is pulled: whether that zooms in.
    zooming: Option<bool>,
}

impl Host {
    pub(super) fn pad_pressed(&mut self, buttons: u16) {
        self.moving = true;
        self.pad.driving = true;
        if !std::mem::replace(&mut self.pad.told, true) {
            self.say("A opens, B goes back, Y shows the menu, the triggers zoom, the right stick moves the map");
        }
        for i in 0..16 {
            if buttons & 1 << i != 0 && self.mode == Mode::Shown {
                self.pad_button(1 << i);
            }
        }
    }

    fn pad_button(&mut self, button: u16) {
        let on_map = !self.map.menu.open && !self.map.palette.open;
        match button {
            pad::UP => self.key(VK_UP),
            pad::DOWN => self.key(VK_DOWN),
            pad::LEFT => self.key(VK_LEFT),
            pad::RIGHT => self.key(VK_RIGHT),
            pad::A if on_map && self.highlighted().is_none() => self.highlight_middle(),
            pad::A => self.key(VK_RETURN),
            pad::B => self.key(VK_ESCAPE),
            // At once, where A first goes closer.
            pad::X if on_map => {
                if let Some((t, _)) = self.highlighted() {
                    // Primary goes to an app that is already running.
                    self.act(if matches!(t, Thing::App(_) | Thing::Dock(_)) { Action::Primary(t) } else { Action::Open(t) });
                }
            }
            pad::Y if self.map.menu.open => self.map.menu.open = false,
            pad::Y if on_map => {
                if let Some((_, r)) = self.highlighted() {
                    if self.item_menu(r.center()) {
                        self.map.menu.step(1);
                    }
                }
            }
            pad::LB | pad::RB if on_map => {
                self.key(if button == pad::LB { VK_PRIOR } else { VK_NEXT });
                self.map.hover = None;
            }
            pad::MENU => {
                self.map.toggle_options();
                if self.map.menu.open {
                    self.map.menu.step(1);
                }
            }
            pad::VIEW => self.toggle(true),
            _ => {}
        }
    }

    /// The highlighted card and where it is, if it can be seen.
    fn highlighted(&self) -> Option<(Thing, R)> {
        let t = self.map.hover.as_ref()?;
        let hit = self.map.hits.iter().rev().find(|h| h.thing.as_ref() == Some(t) && h.rect.intersects(&self.map.vp))?;
        Some((t.clone(), hit.rect))
    }

    /// Starts with the card closest to the middle of the view.
    fn highlight_middle(&mut self) {
        let c = self.map.vp.center();
        let card = |t: &Thing| !matches!(t, Thing::Cluster(_) | Thing::Shelf(_) | Thing::Hub);
        let cards = self.map.hits.iter().filter_map(|h| Some((h.rect.center().dist(c), h.thing.as_ref().filter(|t| card(t))?)));
        let nearest = cards.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1.clone());
        self.map.hover = nearest;
    }

    /// The right stick and the triggers, once per frame. True while they are in use.
    pub(super) fn pad_motion(&mut self, dt: f64) -> bool {
        let (stick, pull) = pad::analog();
        let on_map = self.mode == Mode::Shown && !self.map.menu.open && !self.map.palette.open;
        if !on_map {
            self.pad.zooming = None;
            if std::mem::take(&mut self.pad.panning) {
                self.map.cam.end_drag(1.0);
            }
            return false;
        }
        self.pad.driving |= stick != V2::default() || pull != 0.0;
        self.pad_pan(stick, dt) | self.pad_zoom(pull, dt)
    }

    fn pad_pan(&mut self, stick: V2, dt: f64) -> bool {
        if stick == V2::default() {
            if std::mem::take(&mut self.pad.panning) {
                self.map.cam.end_drag(0.0);
            }
            return false;
        }
        if let Some(path) = self.map.open_text() {
            self.map.assets.reader.scroll(&path, -stick.y * 45.0 * dt);
            return true;
        }
        let speed = 1900.0 * self.map.s * dt;
        self.map.cam.drag(-stick.x * speed, stick.y * speed, dt);
        self.pad.panning = true;
        true
    }

    fn pad_zoom(&mut self, pull: f64, dt: f64) -> bool {
        let inward = pull > 0.0;
        let target = self.highlighted().map(|x| x.1);
        let vp = self.map.vp;
        let aim = target.map_or(vp.center(), |r| V2 { x: r.center().x.clamp(0.0, vp.w), y: r.center().y.clamp(0.0, vp.h) });
        if pull == 0.0 {
            if let Some(inward) = self.pad.zooming.take().filter(|_| self.map.cfg.wheel_mode != WheelMode::Free) {
                self.map.settle_view(aim, inward);
                return true;
            }
            return false;
        }
        let fresh = self.pad.zooming.replace(inward).is_none();
        if inward && fresh && self.open_filling(aim) {
            return true;
        }
        let at = if inward { aim } else { vp.center() };
        if inward {
            self.map.limit_zoom(at);
        }
        self.map.cam.wheel(pull * 2.8 * self.map.cfg.wheel_zoom * dt, at);
        if inward {
            if let Some(r) = target {
                // What is zoomed into comes to the middle.
                let to = self.map.cam.to_world(r).center();
                let k = 1.0 - (-3.5 * pull * dt).exp();
                self.map.cam.c.x += (to.x - self.map.cam.c.x) * k;
                self.map.cam.c.y += (to.y - self.map.cam.c.y) * k;
            }
            self.enter_window_at(aim, 0.72);
        }
        true
    }
}
