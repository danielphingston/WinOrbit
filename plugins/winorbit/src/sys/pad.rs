//! Game controllers, through XInput. A thread of its own reads them: often while the map is
//! shown, and only now and then for the gesture that opens it otherwise.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use orbit_core::V2;
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::XboxController::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::hook::WM_TOGGLE;

/// wParam: the buttons that went down, as `XINPUT_GAMEPAD_*` bits. The left stick counts as the
/// directional pad. 0 when a stick or trigger left its rest.
pub const WM_PAD: u32 = WM_APP + 12;

pub const UP: u16 = XINPUT_GAMEPAD_DPAD_UP.0;
pub const DOWN: u16 = XINPUT_GAMEPAD_DPAD_DOWN.0;
pub const LEFT: u16 = XINPUT_GAMEPAD_DPAD_LEFT.0;
pub const RIGHT: u16 = XINPUT_GAMEPAD_DPAD_RIGHT.0;
pub const A: u16 = XINPUT_GAMEPAD_A.0;
pub const B: u16 = XINPUT_GAMEPAD_B.0;
pub const X: u16 = XINPUT_GAMEPAD_X.0;
pub const Y: u16 = XINPUT_GAMEPAD_Y.0;
pub const LB: u16 = XINPUT_GAMEPAD_LEFT_SHOULDER.0;
pub const RB: u16 = XINPUT_GAMEPAD_RIGHT_SHOULDER.0;
/// The two small buttons in the middle: left (View, Back) and right (Menu, Start).
pub const VIEW: u16 = XINPUT_GAMEPAD_BACK.0;
pub const MENU: u16 = XINPUT_GAMEPAD_START.0;
const DIRECTIONS: u16 = UP | DOWN | LEFT | RIGHT;

/// Seconds both middle buttons are held to open the map.
const HOLD: f64 = 0.5;
/// Seconds until a held direction repeats, and between the repeats.
const REPEAT: (f64, f64) = (0.38, 0.11);

static ON: AtomicBool = AtomicBool::new(true);
/// Right stick (right and up are positive) and right minus left trigger, as `f32` bits.
static ANALOG: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

pub fn enable(on: bool) {
    ON.store(on, Relaxed);
}

/// How far the right stick and the triggers are pushed, each from -1 to 1.
pub fn analog() -> (V2, f64) {
    let v = |i: usize| f32::from_bits(ANALOG[i].load(Relaxed)) as f64;
    (V2 { x: v(0), y: v(1) }, v(2))
}

fn set_analog(v: [f64; 3]) {
    for (a, v) in ANALOG.iter().zip(v) {
        a.store((v as f32).to_bits(), Relaxed);
    }
}

/// `shown` tells whether the map is on the screen.
pub fn watch(map: HWND, shown: Arc<AtomicBool>) {
    let map = map.0 as isize;
    std::thread::spawn(move || {
        let post = |m, w: u16| {
            let _ = unsafe { PostMessageW(HWND(map as _), m, WPARAM(w as usize), LPARAM(0)) };
        };
        let begun = Instant::now();
        let mut keys = Keys::default();
        let mut slots: Vec<u32> = vec![];
        let mut looked: Option<Instant> = None;
        let mut resting = true;
        loop {
            // Asking for a controller that is not there is slow, so that happens rarely.
            if looked.is_none_or(|t| t.elapsed().as_secs() >= 3) {
                looked = Some(Instant::now());
                slots = (0..XUSER_MAX_COUNT).filter(|&i| read(i).is_some()).collect();
            }
            let on = ON.load(Relaxed);
            let state = slots.iter().filter_map(|&i| read(i)).reduce(both).filter(|_| on).unwrap_or_default();
            let now = begun.elapsed().as_secs_f64();
            if shown.load(Relaxed) {
                let pressed = keys.press(now, &state);
                set_analog([state.right.x, state.right.y, state.pull]);
                let rests = state.right == V2::default() && state.pull == 0.0;
                if pressed != 0 || (resting && !rests) {
                    post(WM_PAD, pressed);
                }
                resting = rests;
            } else {
                resting = true;
                set_analog([0.0; 3]);
                if keys.opens(now, &state) {
                    post(WM_TOGGLE, 0);
                }
            }
            std::thread::sleep(Duration::from_millis(match shown.load(Relaxed) {
                _ if !on || slots.is_empty() => 1000,
                true => 8,
                false => 100,
            }));
        }
    });
}

#[derive(Default, Clone, Copy)]
struct State {
    buttons: u16,
    left: V2,
    right: V2,
    /// Right minus left trigger.
    pull: f64,
}

fn read(slot: u32) -> Option<State> {
    let mut s = XINPUT_STATE::default();
    if unsafe { XInputGetState(slot, &mut s) } != ERROR_SUCCESS.0 {
        return None;
    }
    let g = s.Gamepad;
    let trigger = |v: u8| past(v as f64 / 255.0, 0.12);
    Some(State {
        buttons: g.wButtons.0,
        left: stick(g.sThumbLX, g.sThumbLY),
        right: stick(g.sThumbRX, g.sThumbRY),
        pull: trigger(g.bRightTrigger) - trigger(g.bLeftTrigger),
    })
}

/// With several controllers each of them works.
fn both(a: State, b: State) -> State {
    let far = |a: V2, b: V2| if a.x.hypot(a.y) >= b.x.hypot(b.y) { a } else { b };
    State {
        buttons: a.buttons | b.buttons,
        left: far(a.left, b.left),
        right: far(a.right, b.right),
        pull: if a.pull.abs() >= b.pull.abs() { a.pull } else { b.pull },
    }
}

/// What is left of a value beyond the dead zone, stretched to reach 1 again.
fn past(v: f64, dead: f64) -> f64 {
    ((v - dead) / (1.0 - dead)).clamp(0.0, 1.0)
}

/// Sticks never rest at exactly 0. Squared, small movements are finer.
fn stick(x: i16, y: i16) -> V2 {
    let (x, y) = (x as f64 / 32767.0, y as f64 / 32767.0);
    let len = x.hypot(y);
    let k = past(len, 0.24).powi(2) / len.max(1e-6);
    V2 { x: x * k, y: y * k }
}

/// Turns what is held into presses.
#[derive(Default)]
struct Keys {
    held: u16,
    /// When the held direction fires again.
    again: f64,
    /// Since when both middle buttons are held. Infinite once that has opened the map.
    both: Option<f64>,
}

impl Keys {
    /// Buttons, with at most one direction, which can also come from the left stick.
    fn down(&self, s: &State) -> u16 {
        let was = self.held & DIRECTIONS;
        // Squared by `stick`. A held direction is let go later than it is taken.
        let need = if was != 0 { 0.06 } else { 0.16 };
        let stick = match (s.left.x, s.left.y) {
            (x, y) if x.hypot(y) < need => 0,
            (x, y) if x.abs() > y.abs() => if x > 0.0 { RIGHT } else { LEFT },
            (_, y) => if y > 0.0 { UP } else { DOWN },
        };
        let pad = s.buttons & DIRECTIONS;
        let first = || [UP, DOWN, LEFT, RIGHT].into_iter().find(|d| pad & d != 0).unwrap_or(0);
        let one = if pad & was != 0 { was } else { first() };
        s.buttons & !DIRECTIONS | if pad != 0 { one } else { stick }
    }

    fn press(&mut self, now: f64, s: &State) -> u16 {
        let down = self.down(s);
        let mut new = down & !self.held;
        let dir = down & DIRECTIONS;
        if new & DIRECTIONS != 0 {
            self.again = now + REPEAT.0;
        } else if dir != 0 && now >= self.again {
            self.again = now + REPEAT.1;
            new |= dir;
        }
        self.held = down;
        self.both = Some(f64::INFINITY); // held from before the map closes, it does not open it again
        new
    }

    /// While the map is hidden: whether the gesture to open it is complete.
    fn opens(&mut self, now: f64, s: &State) -> bool {
        // What is held now is no press once the map is there.
        self.held = self.down(s);
        self.again = now + REPEAT.0;
        if s.buttons & (VIEW | MENU) != VIEW | MENU {
            self.both = None;
            return false;
        }
        let since = *self.both.get_or_insert(now);
        let done = now - since >= HOLD;
        if done {
            self.both = Some(f64::INFINITY);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(buttons: u16) -> State {
        State { buttons, ..Default::default() }
    }

    #[test]
    fn buttons_fire_once_and_directions_repeat() {
        let mut k = Keys::default();
        assert_eq!(k.press(0.0, &held(A | UP)), A | UP);
        assert_eq!(k.press(0.1, &held(A | UP)), 0);
        assert_eq!(k.press(0.4, &held(A | UP)), UP);
        assert_eq!(k.press(0.45, &held(A | UP)), 0);
        assert_eq!(k.press(0.52, &held(A | UP)), UP);
        assert_eq!(k.press(0.6, &held(0)), 0);
        assert_eq!(k.press(0.7, &held(A)), A);
    }

    #[test]
    fn the_left_stick_is_a_direction_and_noise_is_not() {
        let mut k = Keys::default();
        let at = |x, y| State { left: stick(x, y), ..Default::default() };
        assert_eq!(k.press(0.0, &at(3000, -2500)), 0);
        assert_eq!(k.press(0.1, &at(30000, 9000)), RIGHT);
        // Wavering a little neither lets go nor turns.
        assert_eq!(k.press(0.2, &at(17000, 9000)), 0);
        assert_eq!(k.press(0.3, &at(2000, 31000)), UP);
        assert_eq!(k.press(0.4, &at(0, 0)), 0);
    }

    #[test]
    fn both_middle_buttons_held_open_the_map_once() {
        let mut k = Keys::default();
        assert!(!k.opens(0.0, &held(VIEW)));
        assert!(!k.opens(0.1, &held(VIEW | MENU)));
        assert!(!k.opens(0.5, &held(VIEW | MENU)));
        assert!(k.opens(0.7, &held(VIEW | MENU)));
        assert!(!k.opens(2.0, &held(VIEW | MENU)));
        // Still held when the map appears: no press there.
        assert_eq!(k.press(2.1, &held(VIEW | MENU)), 0);
        assert!(!k.opens(9.0, &held(0)));
        assert!(!k.opens(9.1, &held(VIEW | MENU)) && k.opens(9.7, &held(VIEW | MENU)));
    }
}
