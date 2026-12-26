//! The shortcuts Explorer would handle, when running as the shell.
use orbit_core::Target;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use super::sound::STEP;
use super::{Host, Mode};
use crate::data::loader::Msg;
use crate::data::sound::Ask;
use crate::sys::shellkeys::{self, Do};
use crate::sys::snip;
use crate::ui::hud::Action;
use crate::ui::places;
use crate::ui::world::{pin_thing, Thing};

impl Host {
    /// The shortcuts Explorer would handle.
    pub(super) fn shell_key(&mut self, what: Do) {
        let front = unsafe { GetForegroundWindow() };
        let in_front = front != self.hwnd && !matches!(self.mode, Mode::Shown | Mode::Docked);
        let task = |f: fn() -> Msg| self.map.assets.loader.task(f);
        let silent = || Msg::Done(Ok(String::new()));
        let link = |s: &str| Thing::Link(Target::Open { command: s.into(), args: vec![] });
        match what {
            Do::Explorer => self.open(Thing::Link(places::file_explorer())),
            Do::Settings => self.open(Thing::Link(places::settings())),
            Do::Open(target) => self.open(link(target)),
            Do::Run => task(|| {
                shellkeys::run_dialog();
                Msg::Done(Ok(String::new()))
            }),
            Do::Search | Do::Options => {
                if self.mode != Mode::Shown {
                    self.summon(None);
                }
                self.act(if what == Do::Search { Action::Search } else { Action::Options });
            }
            Do::Desktop => match self.mode {
                Mode::Shown => self.leave(self.came_from, true),
                _ => self.summon(None),
            },
            Do::MinimizeAll => shellkeys::minimize_all(self.map.src.windows.iter().map(|w| w.hwnd)),
            Do::Snip => self.screenshot(0, false),
            Do::Screenshot => self.screenshot(0, true),
            Do::Tile(to) if in_front => {
                let h = front.0 as isize;
                self.map.assets.loader.task(move || {
                    shellkeys::tile(h, to);
                    silent()
                })
            }
            Do::Tile(_) => {}
            Do::Volume(0) => self.sound(Ask::Mute),
            Do::Volume(step) => self.sound(Ask::Change(step as f64 * STEP)),
            Do::Media(m) => self.map.assets.loader.task(move || {
                shellkeys::media(m);
                silent()
            }),
            Do::Pin(n) => {
                if let Some(t) = self.map.cfg.pins.get(n).map(|p| pin_thing(&p.target)) {
                    self.open(t);
                }
            }
        }
    }

    pub(super) fn screenshot(&mut self, delay: u32, whole: bool) {
        if let Err(e) = snip::launch(delay, whole) {
            self.say(e);
        }
    }
}
