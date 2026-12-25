//! Holding the pointer at the bottom centre of the monitor opens (or returns to) home.
use std::time::{Duration, Instant};

use orbit_core::{R, V2};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::sys::windows as wins;

/// Share of the monitor width covered by the centre trigger strip (each side of the middle).
const HALF_BAND: f64 = 0.12;
/// Pixels from the bottom edge that start the dwell timer.
const EDGE_PX: f64 = 4.0;
/// Pixels the pointer must move up before the trigger re-arms.
const LEAVE_PX: f64 = 24.0;

#[derive(Default)]
pub(super) struct HotEdge {
    state: State,
    last: V2,
    /// Checks in a row that found the pointer where it was.
    still: u32,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Idle,
    Dwelling(Instant),
    /// Fired, or in use for something else; waits until the pointer leaves the bottom edge.
    Latched,
}

impl HotEdge {
    /// The edge does not count for now. A pointer left there afterwards does nothing by itself.
    pub(super) fn pause(&mut self) {
        self.state = State::Latched;
    }

    /// True once the pointer has stayed in the bottom-centre strip for `delay_ms`.
    pub(super) fn update(&mut self, p: V2, mon: R, now: Instant, delay_ms: u32, blocked: bool) -> bool {
        if delay_ms == 0 || mon.w < 1.0 || mon.h < 1.0 {
            self.state = State::Idle;
            return false;
        }
        self.still = if p == self.last { self.still.saturating_add(1) } else { 0 };
        self.last = p;
        let in_x = (p.x - mon.center().x).abs() <= mon.w * HALF_BAND;
        let on_edge = in_x && p.y >= mon.bottom() - EDGE_PX && p.y <= mon.bottom();
        let near_edge = in_x && p.y >= mon.bottom() - LEAVE_PX;
        if blocked {
            // A click or drag that ends at the edge is not a wish to go home.
            self.state = if near_edge { State::Latched } else { State::Idle };
            return false;
        }
        match self.state {
            State::Idle => {
                if on_edge {
                    self.state = State::Dwelling(now);
                }
                false
            }
            State::Dwelling(since) => {
                if !on_edge {
                    self.state = State::Idle;
                    return false;
                }
                if now.saturating_duration_since(since) >= Duration::from_millis(delay_ms as u64) {
                    self.state = State::Latched;
                    true
                } else {
                    false
                }
            }
            State::Latched => {
                if !near_edge {
                    self.state = State::Idle;
                }
                false
            }
        }
    }

    /// Milliseconds until the next cursor check is needed. Fewer while nobody moves the mouse.
    pub(super) fn poll_ms(&self, now: Instant, delay_ms: u32) -> u32 {
        match self.state {
            State::Dwelling(since) => {
                let left = Duration::from_millis(delay_ms as u64).saturating_sub(now.saturating_duration_since(since));
                (left.as_millis() as u32).clamp(1, 20)
            }
            State::Idle | State::Latched => 80 << self.still.min(2),
        }
    }
}

/// Current cursor position, its monitor bounds, and whether a mouse button is held.
pub(super) fn probe() -> Option<(V2, R, bool)> {
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        let (mon, _) = wins::monitor_at(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY));
        let held = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0;
        Some((V2 { x: pt.x as f64, y: pt.y as f64 }, mon, held))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fires_after_delay_and_waits_for_pointer_to_leave() {
        let mon = R::new(0.0, 0.0, 1920.0, 1080.0);
        let mid = V2 { x: 960.0, y: 1079.0 };
        let t0 = Instant::now();
        let mut h = HotEdge::default();
        assert!(!h.update(mid, mon, t0, 300, false));
        assert!(!h.update(mid, mon, t0 + Duration::from_millis(200), 300, false));
        assert!(h.update(mid, mon, t0 + Duration::from_millis(300), 300, false));
        // Staying on the edge does not fire again.
        assert!(!h.update(mid, mon, t0 + Duration::from_millis(900), 300, false));
        // Moving slightly up is still inside hysteresis; leaving re-arms it.
        assert!(!h.update(V2 { x: 960.0, y: 1065.0 }, mon, t0 + Duration::from_millis(950), 300, false));
        assert!(!h.update(V2 { x: 960.0, y: 1000.0 }, mon, t0 + Duration::from_millis(1000), 300, false));
        assert!(!h.update(mid, mon, t0 + Duration::from_millis(1050), 300, false));
        assert!(h.update(mid, mon, t0 + Duration::from_millis(1350), 300, false));
    }

    #[test]
    fn ignores_corners_disabled_and_blocked() {
        let mon = R::new(0.0, 0.0, 1920.0, 1080.0);
        let t0 = Instant::now();
        let mut h = HotEdge::default();
        // Corner is outside the centre strip.
        assert!(!h.update(V2 { x: 50.0, y: 1079.0 }, mon, t0, 200, false));
        assert!(!h.update(V2 { x: 50.0, y: 1079.0 }, mon, t0 + Duration::from_millis(500), 200, false));
        // Off (0 ms) never fires.
        assert!(!h.update(V2 { x: 960.0, y: 1079.0 }, mon, t0, 0, false));
        assert!(!h.update(V2 { x: 960.0, y: 1079.0 }, mon, t0 + Duration::from_millis(500), 0, false));
        // Blocked (dragging) cancels dwell.
        assert!(!h.update(V2 { x: 960.0, y: 1079.0 }, mon, t0, 200, false));
        assert!(!h.update(V2 { x: 960.0, y: 1079.0 }, mon, t0 + Duration::from_millis(100), 200, true));
        assert!(!h.update(V2 { x: 960.0, y: 1079.0 }, mon, t0 + Duration::from_millis(250), 200, false));
    }

    #[test]
    fn a_pointer_left_at_the_edge_does_not_open_home() {
        let mon = R::new(0.0, 0.0, 1920.0, 1080.0);
        let (edge, away) = (V2 { x: 960.0, y: 1079.0 }, V2 { x: 960.0, y: 500.0 });
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        // After a click there, and after a full-screen program.
        let mut clicked = HotEdge::default();
        clicked.update(edge, mon, at(0), 400, false);
        clicked.update(edge, mon, at(100), 400, true);
        let mut paused = HotEdge::default();
        paused.pause();
        for mut h in [clicked, paused] {
            assert!((10..200).all(|i| !h.update(edge, mon, at(i * 20), 400, false)));
            h.update(away, mon, at(5000), 400, false);
            h.update(edge, mon, at(5100), 400, false);
            assert!(h.update(edge, mon, at(5500), 400, false));
        }
    }

    #[test]
    fn checks_less_often_while_the_mouse_rests() {
        let mon = R::new(0.0, 0.0, 1920.0, 1080.0);
        let t0 = Instant::now();
        let mut h = HotEdge::default();
        h.update(V2 { x: 500.0, y: 500.0 }, mon, t0, 400, false);
        assert_eq!(h.poll_ms(t0, 400), 80);
        for _ in 0..50 {
            h.update(V2 { x: 500.0, y: 500.0 }, mon, t0, 400, false);
        }
        assert_eq!(h.poll_ms(t0, 400), 320);
        h.update(V2 { x: 501.0, y: 500.0 }, mon, t0, 400, false);
        assert_eq!(h.poll_ms(t0, 400), 80);
    }
}
