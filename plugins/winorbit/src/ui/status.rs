//! What a taskbar shows at its right end: network, sound, battery, notifications, and the menu
//! for the sound.
use orbit_core::command::Panel;
use orbit_core::{Command, Target, R, V2};

use super::a;
use super::cards::Hit;
use super::hud::Action;
use super::map::Map;
use super::menu::Menu;
use super::pills::{Pill, Place};
use super::world::Thing;
use crate::sys::audio::{Output, Sound};
use crate::sys::gfx::{Align, Font, Gfx};
use crate::sys::link::Link;
use crate::sys::menu::{item, Entry};

pub fn sound_glyph(s: Option<Sound>) -> char {
    match s {
        None | Some(Sound { muted: true, .. }) => '\u{E74F}',
        Some(Sound { level: 0, .. }) => '\u{E992}',
        Some(Sound { level: 1..=33, .. }) => '\u{E993}',
        Some(Sound { level: 34..=66, .. }) => '\u{E994}',
        Some(_) => '\u{E995}',
    }
}

fn link_glyph(l: Link) -> char {
    match l {
        Link::None => '\u{F384}',
        Link::Wired => '\u{E839}',
        Link::Wifi(0..=1) => '\u{E872}',
        Link::Wifi(2) => '\u{E873}',
        Link::Wifi(3) => '\u{E874}',
        Link::Wifi(_) => '\u{E701}',
    }
}

fn battery_glyph(percent: u8, mains: bool) -> char {
    let tenth = (percent.min(100) as u32 + 5) / 10;
    let code = match (mains, tenth) {
        (false, 10) => 0xE83F,
        (false, n) => 0xE850 + n,
        (true, 10) => 0xEA93,
        (true, 9) => 0xE83E,
        (true, n) => 0xE85A + n,
    };
    char::from_u32(code).unwrap_or('\u{E83F}')
}

fn sound_panel() -> Action {
    Action::Run(Command::Panel { panel: Panel::Sound })
}

fn page(name: &str) -> Action {
    Action::Open(Thing::Link(Target::Open { command: format!("ms-settings:{name}"), args: vec![] }))
}

/// The slider, which is always the first row.
impl Menu {
    pub fn has_level(&self) -> bool {
        matches!(self.entries.first(), Some(Entry::Level(..)))
    }

    pub fn set_level(&mut self, now: u8, off: bool) {
        if let Some(Entry::Level(level, muted)) = self.entries.first_mut() {
            (*level, *muted) = (now, off);
        }
    }

    /// The arrow keys are on the slider.
    pub fn on_level(&self) -> bool {
        self.has_level() && self.sel == Some((0, 0))
    }
}

impl Map {
    /// From right to left.
    pub(super) fn status(&self) -> Vec<Pill> {
        let t = self.theme_now();
        let pill = |label, glyph, ink, act| Pill { label, glyph: Some(glyph), on: false, act, small: true, place: Place::Status, ink };
        let mut out = vec![];
        if (self.barless || self.tray) && self.cfg.status_icons {
            let panel = |panel| Action::Run(Command::Panel { panel });
            out.push(pill("Notifications", '\u{EA8F}', None, panel(Panel::Notifications)));
            if let Some((percent, mains)) = self.tele.battery {
                let low = (percent <= 20 && !mains).then_some(t.warn);
                out.push(pill("Battery", battery_glyph(percent, mains), low, page("powersleep")));
            }
            let silent = self.sound.is_none_or(|s| s.muted).then_some(t.muted);
            out.push(pill("Sound", sound_glyph(self.sound), silent, sound_panel()));
            let offline = (self.tele.link == Link::None).then_some(t.muted);
            out.push(pill("Network", link_glyph(self.tele.link), offline, page("network-status")));
            out.push(pill("Quick settings", '\u{E9E9}', None, panel(Panel::QuickSettings)));
        }
        if self.tray {
            out.push(pill("Tray icons", '\u{E70E}', None, Action::Run(Command::Panel { panel: Panel::Tray })));
        }
        out
    }

    /// Opens the volume and the outputs above their button.
    pub fn sound_menu(&mut self, now: Sound, outputs: Vec<Output>) {
        self.sound = Some(now);
        let mut rows = vec![Entry::Level(now.level, now.muted), Entry::Line];
        rows.extend(outputs.into_iter().map(|o| Entry::Item(o.name, o.on, Action::Output(o.id.into()))));
        rows.push(Entry::Line);
        rows.push(item("Volume of each app", page("apps-volume")));
        rows.push(item("Sound settings", page("sound")));
        let button = self.hud_hits.iter().find(|h| h.act == sound_panel()).map(|h| V2 { x: h.rect.x, y: h.rect.y });
        let at = button.unwrap_or(V2 { x: self.vp.w, y: self.vp.h - 42.0 * self.ui() });
        self.menu.open(V2 { x: at.x, y: at.y - 8.0 * self.ui() }, false, rows);
    }

    /// The row of a menu with the volume: a button that mutes, the slider, and the number.
    pub(super) fn draw_volume(&self, g: &mut Gfx, row: &R, now: u8, muted: bool, k: f64, hits: &mut Vec<Hit>) {
        let (s, t, y) = (self.ui(), self.theme_now(), row.center().y);
        let (ink, px) = (if muted { t.muted } else { t.accent }, 16.0 * s);
        let icon = sound_glyph(Some(Sound { level: now, muted }));
        g.text(icon.encode_utf8(&mut [0; 4]), Font::Icon, px, row.x + 17.0 * s, y - px * 0.5, 30.0 * s, Align::Center, a(ink, k));
        let track = R::new(row.x + 42.0 * s, y - 2.0 * s, row.w - 100.0 * s, 4.0 * s);
        let done = track.w * now as f64 / 100.0;
        g.fill(&track, 2.0 * s, a(t.border, 0.9 * k));
        g.fill(&R { w: done, ..track }, 2.0 * s, a(ink, k));
        let knob = 7.0 * s;
        g.fill(&R::new(track.x + done - knob, y - knob, knob * 2.0, knob * 2.0), knob, a(ink, k));
        let px = 14.5 * s;
        g.text(&now.to_string(), Font::Body, px, row.right() - 10.0 * s, y - px * 0.68, 40.0 * s, Align::Right, a(t.text, k));
        let hit = |x: f64, w: f64, act| Hit { rect: R::new(x, row.y, w, row.h), act, thing: None };
        hits.push(hit(row.x, 32.0 * s, Action::Mute));
        hits.push(hit(track.x, track.w, Action::Level));
    }

    /// The volume has changed.
    pub fn heard(&mut self, now: Sound) {
        if self.slide.is_none() {
            self.sound = Some(now);
            self.menu.set_level(now.level, now.muted);
        }
    }

    /// Whether the wheel changes the volume here.
    pub fn over_sound(&self, p: V2) -> bool {
        self.menu.open && self.menu.has_level() && self.over_menu(p) || self.hit(p).is_some_and(|h| h.act == sound_panel())
    }

    /// Takes hold of the volume slider if it is at this point.
    pub fn grab_level(&mut self, p: V2) -> bool {
        self.slide = self.hit(p).filter(|h| h.act == Action::Level).map(|h| h.rect);
        self.slide.is_some()
    }

    /// Moves the slider if it is held. Returns the new volume, 0 to 1.
    pub fn drag_level(&mut self, p: V2) -> Option<f64> {
        let v = level_at(&self.slide?, p.x);
        let now = Sound { level: (v * 100.0).round() as u8, muted: false };
        self.sound = Some(now);
        self.menu.set_level(now.level, now.muted);
        Some(v)
    }
}

fn level_at(track: &R, x: f64) -> f64 {
    ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_follow_the_level() {
        let at = |level, muted| sound_glyph(Some(Sound { level, muted }));
        assert_eq!([at(0, false), at(10, false), at(50, false), at(100, false)], ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}']);
        assert_eq!((at(50, true), sound_glyph(None)), ('\u{E74F}', '\u{E74F}'));
        assert_eq!((battery_glyph(100, false), battery_glyph(4, false), battery_glyph(96, true)), ('\u{E83F}', '\u{E850}', '\u{EA93}'));
        assert_eq!((battery_glyph(50, true), battery_glyph(85, true)), ('\u{E85F}', '\u{E83E}'));
    }

    #[test]
    fn a_slider_ends_at_its_edges() {
        let track = R::new(100.0, 0.0, 200.0, 30.0);
        assert_eq!([0.0, 100.0, 150.0, 300.0, 900.0].map(|x| level_at(&track, x)), [0.0, 0.0, 0.25, 1.0, 1.0]);
    }
}
