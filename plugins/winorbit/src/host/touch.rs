//! Native multi-touch input via `WM_POINTER*`: tap, double-tap, long-press context menu,
//! single-finger pan / text-scroll / card-drag / block-drag, and two-finger pinch-to-zoom + pan.
use std::time::Instant;

use orbit_core::V2;
use windows::Win32::Foundation::WPARAM;

use super::Host;

pub(super) const WM_POINTERUPDATE: u32 = 0x0245;
pub(super) const WM_POINTERDOWN: u32 = 0x0246;
pub(super) const WM_POINTERUP: u32 = 0x0247;
pub(super) const WM_POINTERCAPTURECHANGED: u32 = 0x024C;
const PT_TOUCH: u32 = 2;

const LONG_SHOW_MS: u64 = 130;
const LONG_FIRE_MS: u64 = 460;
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

#[derive(Clone, Copy)]
struct Contact {
    id: u32,
    start: V2,
    pos: V2,
    last: V2,
    down_at: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Gesture { #[default] Idle, Waiting, Pan, Block, Card, Text, Slider, Bar, Pinch, LongPressed }

pub(super) struct Touch {
    contacts: Vec<Contact>,
    mode: Gesture,
    on_hud: bool,
    had_pinch: bool,
    pinch_mid: V2,
    pinch_dist: f64,
    last_move: Instant,
    last_tap: Option<(V2, Instant)>,
}

impl Default for Touch {
    fn default() -> Self {
        Self { contacts: vec![], mode: Gesture::Idle, on_hud: false, had_pinch: false, pinch_mid: V2::default(), pinch_dist: 0.0, last_move: Instant::now(), last_tap: None }
    }
}

impl Touch {
    pub(super) fn clear(&mut self) {
        self.contacts.clear();
        (self.mode, self.on_hud, self.had_pinch) = (Gesture::Idle, false, false);
    }

    pub(super) fn active(&self) -> bool {
        !self.contacts.is_empty()
    }

    /// True while a single resting finger is charging a long-press ring.
    pub(super) fn needs_tick(&self) -> bool {
        self.contacts.len() == 1 && self.mode == Gesture::Waiting && !self.on_hud
    }

    fn sync_pinch(&mut self) {
        if self.contacts.len() >= 2 {
            (self.pinch_mid, self.pinch_dist) = pair(self.contacts[0].pos, self.contacts[1].pos);
        }
    }
}

/// Midpoint and distance between two touch contacts.
fn pair(a: V2, b: V2) -> (V2, f64) {
    (V2 { x: (a.x + b.x) * 0.5, y: (a.y + b.y) * 0.5 }, a.dist(b))
}

/// Log-zoom delta from previous and current finger separation, clamped against jitter spikes.
fn pinch_dlz(prev_dist: f64, dist: f64) -> Option<f64> {
    (prev_dist > 10.0 && dist > 10.0).then(|| (dist / prev_dist).ln().clamp(-0.35, 0.35))
}

/// Long-press ring progress in `0..=1`, or `None` before the visual ring fades in.
fn ring_progress(elapsed_ms: u64) -> Option<f64> {
    (elapsed_ms >= LONG_SHOW_MS).then(|| ((elapsed_ms - LONG_SHOW_MS) as f64 / (LONG_FIRE_MS - LONG_SHOW_MS) as f64).clamp(0.0, 1.0))
}

impl Host {
    pub(super) fn touch_down(&mut self, id: u32, pos: V2) {
        (self.pad.driving, self.settle, self.mouse, self.map.pointer) = (false, None, pos, pos);
        let now = Instant::now();
        self.touch.contacts.retain(|c| c.id != id);
        self.touch.contacts.push(Contact { id, start: pos, pos, last: pos, down_at: now });
        self.touch.last_move = now;
        if self.touch.contacts.len() >= 2 {
            self.cancel_single_touch();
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
                self.touch.mode = if self.map.open_text().is_some() && self.map.scroll_text(pos, -(pos.y - last.y) / (22.0 * s)) {
                    Gesture::Text
                } else if self.map.take(start) { Gesture::Block }
                else if self.map.begin_card_drag(start) { Gesture::Card }
                else { Gesture::Pan };
                self.moving = true;
            }
            Gesture::Waiting if self.map.menu.open => self.moving |= self.map.point_menu(pos),
            Gesture::Block => { self.map.carry(V2 { x: pos.x - start.x, y: pos.y - start.y }, false); self.moving = true; }
            Gesture::Card => { self.map.move_card_drag(pos); self.moving = true; }
            Gesture::Text => { self.map.scroll_text(pos, -(pos.y - last.y) / (22.0 * s)); self.moving = true; }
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
            (self.touch.mode, self.touch.last_move) = (Gesture::Pan, Instant::now());
            if self.map.photo.open {
                self.map.end_pinch_photo();
                self.map.grab_photo(at);
                // It may have been closed by that. The rest of the gesture is not meant for the map.
                (self.map.photo_dragging, self.touch.mode) = (true, if self.map.photo.open { Gesture::Pan } else { Gesture::LongPressed });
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
            Gesture::Block => {
                if let Some(cfg) = self.map.drop_block(true) {
                    self.edit(cfg);
                }
                self.moving = true;
            }
            Gesture::Card => {
                self.finish_card_drop();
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
            Gesture::Pinch => {
                if !self.map.photo.open {
                    self.map.cam.end_drag(0.04);
                }
                self.moving = true;
            }
            Gesture::Waiting if !had_pinch => self.touch_tap(pos),
            _ => {}
        }
        // Nothing stays pointed at.
        self.map.pointer = V2 { x: -1e5, y: -1e5 };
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
    }

    /// Drives the touch long-press feedback ring and opens the context menu after `LONG_FIRE_MS`.
    pub(super) fn touch_tick(&mut self) {
        if !self.touch.needs_tick() || self.map.menu.open || self.map.palette.open {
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
        if self.map.dragging_card() {
            self.map.cancel_card_drag();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_and_pinch_dlz_measure_spread_and_ignore_tiny_distances() {
        let (mid, dist) = pair(V2 { x: 100.0, y: 200.0 }, V2 { x: 200.0, y: 200.0 });
        assert_eq!(mid, V2 { x: 150.0, y: 200.0 });
        assert!((dist - 100.0).abs() < 1e-6);
        assert!(pinch_dlz(5.0, 50.0).is_none());
        let zoom_in = pinch_dlz(100.0, 120.0).unwrap();
        assert!(zoom_in > 0.18 && zoom_in < 0.19);
        assert_eq!(pinch_dlz(100.0, 500.0), Some(0.35));
    }

    #[test]
    fn long_press_ring_waits_then_fills_to_one() {
        assert_eq!(ring_progress(0), None);
        assert_eq!(ring_progress(LONG_SHOW_MS - 1), None);
        assert_eq!(ring_progress(LONG_SHOW_MS), Some(0.0));
        assert!(ring_progress(300).unwrap() > 0.5);
        assert_eq!(ring_progress(LONG_FIRE_MS), Some(1.0));
    }
}
