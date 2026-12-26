//! The volume, from the wheel, the keys and the sound menu.
use orbit_core::V2;

use super::Host;
use crate::data::sound::Ask;
use crate::sys::audio::Sound;

/// Percent per notch of the wheel or press of a key, as Windows does it.
pub(super) const STEP: f64 = 2.0;

impl Host {
    pub(super) fn sound(&mut self, ask: Ask) {
        let _ = self.speaker.send(ask); // its thread never ends
    }

    pub(super) fn sound_changed(&mut self, r: Result<Sound, String>) {
        self.moving = true;
        match r {
            Err(e) => self.say(e),
            Ok(now) => {
                self.map.heard(now);
                if !(self.map.menu.open && self.map.menu.has_level()) {
                    self.say(if now.muted { "Muted".into() } else { format!("Volume {}%", now.level) });
                }
            }
        }
    }

    /// The wheel over the sound button or its menu.
    pub(super) fn wheel_sounds(&mut self, notches: f64) -> bool {
        let here = self.map.over_sound(self.mouse);
        if here {
            self.sound(Ask::Change(notches * STEP));
        }
        here
    }

    pub(super) fn slide(&mut self, p: V2) -> bool {
        let Some(v) = self.map.drag_level(p) else { return false };
        self.sound(Ask::Set(v));
        self.dirty = true;
        true
    }
}
