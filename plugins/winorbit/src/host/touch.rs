//! Native multi-touch input via `WM_POINTER*`: tap, double-tap, single-finger pan and text-scroll, two-finger
//! pinch-to-zoom and pan, and holding. A held finger opens the menu, and carries the block, card or window when it moves
//! on. A swipe always moves the map: what is under it would otherwise decide, which nobody can see beforehand.
use std::time::Instant;

use orbit_core::V2;
use windows::Win32::Foundation::WPARAM;

use super::contacts::{pair, pinch_dlz, ring_progress, Contact, Gesture, LONG_FIRE_MS};
use super::fingers::Lift;
use super::Host;

pub(super) const WM_POINTERUPDATE: u32 = 0x0245;
pub(super) const WM_POINTERDOWN: u32 = 0x0246;
pub(super) const WM_POINTERUP: u32 = 0x0247;
pub(super) const WM_POINTERCAPTURECHANGED: u32 = 0x024C;
pub(super) const WM_POINTERACTIVATE: u32 = 0x024B;
const PT_TOUCH: u32 = 2;

const DOUBLE_TAP_MS: u128 = 380;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetPointerType(pointer_id: u32, pointer_type: *mut u32) -> i32;
}

/// True when this `WM_POINTER*` message belongs to a touchscreen finger (leaves mouse/pen alone).
pub(super) unsafe fn is_touch_pointer(w: WPARAM) -> bool {
    let mut pt = 0u32;
    GetPointerType((w.0 & 0xFFFF) as u32, &mut pt) != 0 && pt == PT_TOUCH
}

impl Host {
    pub(super) fn touch_down(&mut self, id: u32, pos: V2) {
        (self.pad.driving, self.settle, self.mouse, self.map.pointer) = (false, None, pos, pos);
        let now = Instant::now();
        self.touch.contacts.retain(|c| c.id != id);
        self.touch.contacts.push(Contact { id, start: pos, pos, last: pos, down_at: now });
        (self.touch.last_move, self.touch.flick) = (now, 0.0);
        if self.touch.contacts.len() >= 2 {
            self.cancel_single_touch();
            if self.map.guide {
                return;
            }
            self.touch.zoomed = 0.0;
            self.map.menu.open = false;
            self.touch.sync_pinch();
            (self.touch.mode, self.touch.had_pinch, self.moving) = (Gesture::Pinch, true, true);
            return;
        }
        self.touch.had_pinch = false;
        if self.map.widget_focus.is_some()
            && !matches!(self.map.hit(pos).map(|h| &h.act), Some(crate::ui::hud::Action::Widget(crate::ui::widgets::WidgetAct::Focus(_))))
        {
            (self.map.widget_focus, self.dirty) = (None, true);
            self.map.widget_draft.clear();
        }
        if self.map.menu.open && !self.map.over_menu(pos) {
            (self.map.menu.open, self.touch.mode, self.moving) = (false, Gesture::LongPressed, true);
        } else if self.map.tray_popup.open && !self.map.over_tray_popup(pos) {
            self.map.tray_popup.close();
            (self.touch.mode, self.moving) = (Gesture::LongPressed, true);
        } else if self.map.grab_level(pos) {
            self.slide(pos);
            self.touch.mode = Gesture::Slider;
        } else if self.map.grab_bar(pos) {
            (self.touch.mode, self.dirty) = (Gesture::Bar, true);
        } else {
            // A button must not grow away from under the finger.
            if !self.map.over_hud(pos) {
                self.size_controls(Some(true));
            }
            (self.touch.on_hud, self.touch.mode) = (self.map.over_hud(pos) && !self.map.photo.open, Gesture::Waiting);
            if self.map.menu.open {
                self.moving |= self.map.point_menu(pos);
            }
        }
    }

    pub(super) fn touch_move(&mut self, id: u32, pos: V2) {
        let Some(c) = self.touch.contacts.iter_mut().find(|c| c.id == id) else { return };
        (c.last, c.pos, self.mouse) = (c.pos, pos, pos);
        let (start, last) = (c.start, c.last);
        let now = Instant::now();
        if self.touch.contacts.len() >= 2 && self.touch.mode == Gesture::Pinch {
            let (mid, dist) = pair(self.touch.contacts[0].pos, self.touch.contacts[1].pos);
            let (dx, dy) = (mid.x - self.touch.pinch_mid.x, mid.y - self.touch.pinch_mid.y);
            if let Some(dlz) = pinch_dlz(self.touch.pinch_dist, dist) {
                if self.map.photo.open {
                    self.map.pinch_photo(dlz.exp(), mid, V2 { x: dx, y: dy });
                } else {
                    self.map.limit_zoom(mid);
                    self.map.cam.pinch(dlz, dx, dy, mid);
                    self.touch.zoomed += dlz;
                    if dlz > 0.002 {
                        self.enter_window_at(mid, 0.78);
                    }
                }
                self.moving = true;
            }
            (self.touch.pinch_mid, self.touch.pinch_dist, self.touch.last_move) = (mid, dist, now);
            return;
        }
        let s = self.map.s;
        match self.touch.mode {
            Gesture::Slider => { self.slide(pos); }
            Gesture::Bar => { self.map.drag_bar(pos); self.dirty = true; }
            Gesture::Waiting if self.map.photo.open && !self.map.menu.open && pos.dist(start) > 10.0 * s => {
                (self.map.touch_ring, self.map.photo_dragging, self.touch.mode, self.moving) = (None, true, Gesture::Pan, true);
                self.map.grab_photo(start);
                self.map.drag_photo(pos, V2 { x: pos.x - last.x, y: pos.y - last.y }, 0.008);
            }
            Gesture::Waiting if !self.touch.on_hud && !self.map.menu.open && pos.dist(start) > 10.0 * s => {
                self.map.touch_ring = None;
                // Up and down reads a text that fills the view. Sideways moves the map there too.
                let reads = (pos.y - start.y).abs() > (pos.x - start.x).abs() && self.map.reads(start);
                self.touch.mode = if reads { Gesture::Text } else { Gesture::Pan };
                self.moving = true;
            }
            Gesture::Waiting if self.map.menu.open => self.moving |= self.map.point_menu(pos),
            Gesture::LongPressed if self.touch.lift != Lift::Nothing && pos.dist(start) > 12.0 * s => {
                let lift = std::mem::take(&mut self.touch.lift);
                (self.touch.mode, self.moving) = (if self.carry_off(lift, pos) { Gesture::Carry } else { Gesture::LongPressed }, true);
            }
            Gesture::Carry => { self.carry_on(start, pos); self.moving = true; }
            Gesture::Text => {
                let (dy, dt) = (pos.y - last.y, self.touch.last_move.elapsed().as_secs_f64().max(1e-3));
                self.map.drag_text(pos, dy);
                self.touch.flick = orbit_core::lerp(self.touch.flick, dy / dt, 1.0 - (-dt / 0.04).exp());
                self.moving = true;
            }
            Gesture::Pan => {
                if self.map.photo.open { self.map.drag_photo(pos, V2 { x: pos.x - last.x, y: pos.y - last.y }, self.touch.last_move.elapsed().as_secs_f64()); }
                else { self.map.cam.drag(pos.x - last.x, pos.y - last.y, self.touch.last_move.elapsed().as_secs_f64()); }
                self.moving = true;
            }
            _ => {}
        }
        self.touch.last_move = now;
    }

    pub(super) fn touch_up(&mut self, id: u32, pos: V2, cancelled: bool) {
        self.touch.contacts.retain(|c| c.id != id);
        (self.map.touch_ring, self.map.slide, self.map.bar) = (None, None, None);
        // Smooth 2-to-1 finger handoff: continue panning from the remaining finger with zero jump.
        if self.touch.contacts.len() == 1 && self.touch.mode == Gesture::Pinch {
            let rem = &mut self.touch.contacts[0];
            (rem.start, rem.last) = (rem.pos, rem.pos);
            let at = rem.pos;
            // On the map it has to move a little first: two fingers are never lifted at once, and that is no pan.
            (self.touch.mode, self.touch.last_move) = (Gesture::Waiting, Instant::now());
            if self.map.photo.open {
                self.map.end_pinch_photo();
                self.map.grab_photo(at);
                // It may have been closed by that. The rest of the gesture is not meant for the map.
                (self.map.photo_dragging, self.touch.mode) = (true, if self.map.photo.open { Gesture::Pan } else { Gesture::LongPressed });
            } else {
                self.pinched(at, self.touch.zoomed.exp());
            }
            return;
        }
        if !self.touch.contacts.is_empty() {
            self.touch.sync_pinch();
            return;
        }
        let mode = std::mem::replace(&mut self.touch.mode, Gesture::Idle);
        let had_pinch = std::mem::replace(&mut self.touch.had_pinch, false);
        if cancelled {
            return self.cancel_single_touch();
        }
        match mode {
            Gesture::Carry => {
                self.put_down();
                self.moving = true;
            }
            // A flicked text goes on a little.
            Gesture::Text if self.touch.last_move.elapsed().as_secs_f64() < 0.06 => {
                self.map.drag_text(pos, self.touch.flick * 0.3);
                self.moving = true;
            }
            Gesture::Pan => {
                if std::mem::take(&mut self.map.photo_dragging) {
                    self.map.drop_photo(self.touch.last_move.elapsed().as_secs_f64());
                } else {
                    self.map.cam.end_drag(self.touch.last_move.elapsed().as_secs_f64());
                }
                self.moving = true;
            }
            Gesture::Waiting if !had_pinch => self.touch_tap(pos),
            _ => {}
        }
        // Nothing stays pointed at.
        self.map.pointer = V2 { x: -1e5, y: -1e5 };
        self.offer_guide();
    }

    fn touch_tap(&mut self, pos: V2) {
        (self.mouse, self.map.pointer) = (pos, pos);
        let dbl = self.touch.last_tap.is_some_and(|(p, t)| t.elapsed().as_millis() < DOUBLE_TAP_MS && p.dist(pos) < 32.0 * self.map.s);
        if dbl && (self.last_click.is_some() || self.map.photo.open) {
            self.touch.last_tap = None;
            if self.map.photo.open { self.photo_double(pos, true) } else { self.double_click() }
        } else {
            self.touch.last_tap = Some((pos, Instant::now()));
            if self.map.photo.open { self.photo_tap(pos) } else { self.click_at(pos) }
        }
        self.ask_keyboard();
    }

    /// Drives the touch long-press feedback ring and opens the context menu after `LONG_FIRE_MS`.
    pub(super) fn touch_tick(&mut self) {
        self.drop_keyboard();
        if !self.touch.needs_tick() || self.map.menu.open || self.map.palette.open || self.map.guide {
            self.dirty |= self.map.touch_ring.take().is_some();
            return;
        }
        let c = self.touch.contacts[0];
        let ms = c.down_at.elapsed().as_millis() as u64;
        if ms >= LONG_FIRE_MS {
            (self.map.touch_ring, self.touch.mode, self.mouse, self.moving) = (None, Gesture::LongPressed, c.pos, true);
            if self.map.photo.open {
                self.photo_menu(c.pos);
            } else if self.map.tray_popup.open {
                if let Some(crate::ui::hud::Action::Tray(crate::ui::tray_popup::TrayAct::Click(h, u))) = self.map.hit(c.pos).map(|x| x.act.clone()) {
                    let pos = self.on_screen(Some(c.pos)).unwrap_or((0, 0));
                    self.map.tray_popup.close();
                    crate::sys::tray_host::click(h, u, false, pos);
                }
            } else {
                self.touch.lift = self.liftable(c.start);
                self.item_menu(c.pos);
            }
        } else if let Some(prog) = ring_progress(ms) {
            (self.map.touch_ring, self.dirty) = (Some((c.pos, prog)), true);
        }
    }

    fn cancel_single_touch(&mut self) {
        (self.map.touch_ring, self.map.slide, self.map.bar) = (None, None, None);
        if self.map.holding() {
            self.map.drop_block(false);
        }
        self.map.cancel_card_drag();
        (self.map.split, self.touch.lift) = (None, Lift::Nothing);
    }
}
