//! The fingers on the screen, and what they are doing.
use std::time::Instant;

use orbit_core::V2;

use super::fingers::Lift;

const LONG_SHOW_MS: u64 = 130;
pub(super) const LONG_FIRE_MS: u64 = 460;

#[derive(Clone, Copy)]
pub(super) struct Contact {
    pub(super) id: u32,
    pub(super) start: V2,
    pub(super) pos: V2,
    pub(super) last: V2,
    pub(super) down_at: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Gesture { #[default] Idle, Waiting, Pan, Carry, Text, Slider, Bar, Pinch, LongPressed }

pub(super) struct Touch {
    pub(super) contacts: Vec<Contact>,
    pub(super) mode: Gesture,
    pub(super) on_hud: bool,
    pub(super) had_pinch: bool,
    pub(super) pinch_mid: V2,
    pub(super) pinch_dist: f64,
    pub(super) last_move: Instant,
    pub(super) last_tap: Option<(V2, Instant)>,
    /// What the held finger would carry.
    pub(super) lift: Lift,
    /// How fast a text goes up or down, in pixels per second, and how much two fingers have zoomed.
    pub(super) flick: f64,
    pub(super) zoomed: f64,
    /// Where the mouse was when it was last seen to move.
    pub(super) mouse: Option<V2>,
    /// We have brought up the keyboard on the screen.
    pub(super) keyboard: bool,
}

impl Default for Touch {
    fn default() -> Self {
        Self { contacts: vec![], mode: Gesture::Idle, on_hud: false, had_pinch: false, pinch_mid: V2::default(), pinch_dist: 0.0, last_move: Instant::now(), last_tap: None, lift: Lift::Nothing, flick: 0.0, zoomed: 0.0, mouse: None, keyboard: false }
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
        self.contacts.len() == 1 && self.mode == Gesture::Waiting && !self.on_hud && !self.had_pinch
    }

    pub(super) fn sync_pinch(&mut self) {
        if self.contacts.len() >= 2 {
            (self.pinch_mid, self.pinch_dist) = pair(self.contacts[0].pos, self.contacts[1].pos);
        }
    }
}

/// Midpoint and distance between two touch contacts.
pub(super) fn pair(a: V2, b: V2) -> (V2, f64) {
    (V2 { x: (a.x + b.x) * 0.5, y: (a.y + b.y) * 0.5 }, a.dist(b))
}

/// Log-zoom delta from previous and current finger separation, clamped against jitter spikes.
pub(super) fn pinch_dlz(prev_dist: f64, dist: f64) -> Option<f64> {
    (prev_dist > 10.0 && dist > 10.0).then(|| (dist / prev_dist).ln().clamp(-0.35, 0.35))
}

/// Long-press ring progress in `0..=1`, or `None` before the visual ring fades in.
pub(super) fn ring_progress(elapsed_ms: u64) -> Option<f64> {
    (elapsed_ms >= LONG_SHOW_MS).then(|| ((elapsed_ms - LONG_SHOW_MS) as f64 / (LONG_FIRE_MS - LONG_SHOW_MS) as f64).clamp(0.0, 1.0))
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
