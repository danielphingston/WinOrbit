//! When to listen to the music, and the choices about it.
use orbit_core::config::{Colours, Visual};
use orbit_core::Command;

use super::{Host, Mode};
use crate::data::listen::Want;

impl Host {
    /// Listens only while something on the screen moves to it.
    pub(super) fn listen(&mut self) {
        let map = &self.map;
        let v = &map.cfg.visualiser;
        let shown = matches!(self.mode, Mode::Shown | Mode::Leaving { .. }) && !map.tele.game;
        let on_battery = matches!(map.tele.battery, Some((_, false)));
        let want = (shown && map.pulses()).then(|| Want {
            calm: v.calm || map.still,
            players_only: v.players_only,
            cover: v.effect.ring() && v.colours == Colours::Cover,
            hz: if on_battery { 30 } else { v.frames.hz() },
        });
        if self.listener.set(want) && want.is_none() {
            self.map.pulse.now = Default::default();
            self.dirty = true;
        }
    }

    pub(super) fn visualise(&mut self, c: Command) {
        let set = |s: &mut Self, f: &dyn Fn(&mut Visual)| s.change(|cfg| f(&mut cfg.visualiser));
        match c {
            Command::Visualiser { effect } => {
                set(self, &|v| v.effect = effect);
                self.say(match effect {
                    e if e.wallpaper() && self.map.cfg.wallpaper.is_none() => "The living wallpaper needs one: Options > Wallpaper".into(),
                    e => format!("Visualiser: {}", e.label()),
                });
            }
            Command::VisualColours { colours } => set(self, &|v| v.colours = colours),
            Command::VisualStrength { strength } => set(self, &|v| v.strength = strength),
            Command::VisualFrames { frames } => set(self, &|v| v.frames = frames),
            Command::VisualCalm { on } => set(self, &|v| v.calm = on),
            Command::VisualPlayersOnly { on } => set(self, &|v| v.players_only = on),
            _ => {}
        }
    }
}
