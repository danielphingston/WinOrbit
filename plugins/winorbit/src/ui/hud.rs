//! Fixed overlay: breadcrumbs, view switch, search palette, toasts. Drawn on its own
//! window because live previews always sit above the map's own pixels.
use std::sync::Arc;

use orbit_core::{Command, R};

use super::cards::Hit;
use super::map::Map;
use super::world::Thing;
use super::pills::{fit, Pill, Place};
use super::{a, palette};
use crate::data::loader::ImgSrc;
use crate::sys::gfx::{Align, Font, Gfx};

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// What a click does: go to it, whatever "it" is.
    Primary(Thing),
    /// Open or launch with the shell.
    Open(Thing),
    Close(isize),
    /// Puts a window on this half of the screen.
    Split(isize, orbit_core::Side),
    Terminal(Arc<str>),
    Fly(R),
    Home,
    /// Zoom out one level (toward Home).
    Back,
    Run(Command),
    Ask(String),
    Search,
    /// The menu with motion, Alt+Tab, layout and theme choices.
    Options,
    /// The menu with lock, sleep, restart and shut down.
    Power,
    /// A row of the open menu: its level and number.
    MenuRow(usize, usize),
    /// The volume slider, which is dragged.
    Level,
    Mute,
    /// Plays sound on this output from now on.
    Output(Arc<str>),
    Unpin,
    UnpinTarget(Thing),
    /// Move a pinned item into a pin group (`None` = default Pinned block).
    MovePin(Thing, Option<Arc<str>>),
    /// Opens the quick "Add to <group>" menu for Pinned (`None`) or a pin group.
    AddPinMenu(Option<Arc<str>>),
    /// Opens a native folder or file picker and pins the chosen item into `group`.
    PickFolder(Option<Arc<str>>),
    PickFile(Option<Arc<str>>),
    DeleteGroup(Arc<str>),
    PickWallpaper,
    /// Makes a block larger or smaller by a factor.
    Scale(Arc<str>, f64),
    ResetBlock(Arc<str>),
    /// Make a picture the wallpaper of Windows itself.
    WindowsWallpaper(Arc<str>),
    /// Open the search box with this already typed.
    Type(&'static str),
    /// Interactive action inside a Home side widget (sticky note, to-do list, etc.).
    Widget(super::widgets::WidgetAct),
    /// Action inside the in-home photo viewer overlay.
    Photo(super::photo_viewer::PhotoAct),
    /// Open this photo in the in-home photo viewer regardless of the default toggle.
    ViewPhoto(Arc<str>),
    /// Shows what is in a folder as a grid.
    ViewFolder(Arc<str>),
    /// Open this file directly in Windows' default external app.
    OpenExternal(Arc<str>),
    /// Fly to the off-screen Left or Right widget wing outside Home.
    Wing(orbit_core::Side),
    /// Native system-tray icon popup action.
    Tray(super::tray_popup::TrayAct),
}

impl Map {
    pub fn draw_hud(&mut self, g: &mut Gfx) {
        let (s, t, vp) = (self.s, self.theme_now(), self.vp);
        self.hud_hits.clear();
        let strip_h = 34.0 * s;
        let y = vp.h - strip_h - 8.0 * s;
        let px = 13.0 * s;
        let ty = y + strip_h / 2.0 - px * 0.68;

        // Breadcrumbs (+ one-tap Back button whenever zoomed in).
        let mut crumbs: Vec<(String, Action)> = vec![];
        if !self.at_home() {
            crumbs.push(("← Back".into(), Action::Back));
        }
        crumbs.push(("Home".into(), Action::Home));
        crumbs.extend(self.crumbs.iter().map(|c| (c.title.clone(), Action::Fly(c.world))));
        let widths: Vec<f64> =
            crumbs.iter().map(|(n, _)| g.text_width(n, Font::Body, px).min(220.0 * s) + 22.0 * s).collect();
        let bar = R::new(14.0 * s, y, widths.iter().sum::<f64>() + 10.0 * s, strip_h);
        g.fill(&bar, 9.0 * s, a(t.card, 0.92));
        g.stroke(&bar, 9.0 * s, s, a(t.border, 0.6));
        let mut x = bar.x + 5.0 * s;
        let last = crumbs.len() - 1;
        for (i, ((name, act), w)) in crumbs.into_iter().zip(widths).enumerate() {
            let c = if i == last { t.text } else { t.text2 };
            g.text(&name, Font::Body, px, x + 9.0 * s, ty, w - 18.0 * s, Align::Left, c);
            if i < last {
                g.text("›", Font::Body, px, x + w - 4.0 * s, ty, px * 2.0, Align::Left, t.muted);
            }
            self.hud_hits.push(Hit { rect: R::new(x, y, w, strip_h), act, thing: None });
            x += w;
        }

        // Buttons, right-aligned.
        let (icon, gap) = (36.0 * s, 6.0 * s);
        let mut x = vp.w - 14.0 * s;
        let mut pills = self.pills();
        let width = |p: &Pill| if p.small { icon } else { g.text_width(p.label, Font::Body, px) + 22.0 * s };
        let widths: Vec<f64> = pills.iter().map(width).collect();
        fit(&mut pills, &widths, icon, gap, x - bar.right() - 10.0 * s);
        let unfold = self.unfold.x.clamp(0.0, 1.0);
        let mut placed: Vec<(Pill, R, f64)> = vec![];
        for (p, w) in pills.into_iter().zip(widths) {
            let w = if p.small { icon } else { w };
            if p.place == Place::Status && placed.last().is_some_and(|l| l.0.place == Place::Status) {
                x += gap; // side by side
            }
            x -= w;
            // They slide out from behind the ones that stay, which are drawn last.
            let k = if p.place == Place::Row { unfold } else { 1.0 };
            placed.push((p, R::new(x + (1.0 - k) * 40.0 * s, y, w, strip_h), k));
            x -= gap;
        }
        let mut status = placed.iter().filter(|p| p.0.place == Place::Status).map(|p| p.1);
        let mut group = status.next().map(|right| {
            let left = status.next_back().unwrap_or(right);
            R { w: right.right() - left.x, ..left }
        });
        for (p, r, k) in placed.into_iter().rev().filter(|p| p.2 > 0.01) {
            let back = if p.place == Place::Status { group.take() } else { Some(r) };
            if let Some(b) = back {
                g.fill(&b, 9.0 * s, if p.on { a(t.accent, 0.95 * k) } else { a(t.card, 0.92 * k) });
                if !p.on {
                    g.stroke(&b, 9.0 * s, s, a(t.border, 0.6 * k));
                }
            }
            let ink = a(p.ink.unwrap_or(if p.on { t.bg } else { t.text2 }), k);
            match p.glyph.filter(|_| p.small) {
                Some(c) => g.text(c.encode_utf8(&mut [0; 4]), Font::Icon, 15.0 * s, r.center().x, r.center().y - 7.5 * s, r.w, Align::Center, ink),
                None => g.text(p.label, Font::Body, px, r.center().x, ty, r.w, Align::Center, ink),
            };
            if p.place != Place::Row || self.cfg.buttons_open {
                self.hud_hits.push(Hit { rect: r, act: p.act, thing: None });
            }
        }

        // Above the map and its buttons, below menus and messages.
        if self.photo.visible() {
            self.draw_photo_viewer(g);
        } else {
            self.draw_wing_tabs(g);
        }
        if let Some((text, fade)) = self.toast_now() {
            let w = g.text_width(&text, Font::Body, px).min(vp.w * 0.5) + 30.0 * s;
            let r = R::new((vp.w - w) / 2.0, y - strip_h - 10.0 * s * fade, w, strip_h);
            g.fill(&r, 9.0 * s, a(t.card_hi, 0.96 * fade));
            g.stroke(&r, 9.0 * s, s, a(t.accent, 0.5 * fade));
            g.text(&text, Font::Body, px, vp.w / 2.0, r.y + strip_h / 2.0 - px * 0.68, w, Align::Center, a(t.text, fade));
        }
        if let Some(sel) = self.selected {
            self.switcher_label(g, sel);
        }
        if self.palette.show.x > 0.01 {
            self.draw_palette(g);
        }
        if self.menu.visible() {
            self.draw_menu(g);
        }
        if self.tray_popup.visible() {
            self.draw_tray_popup(g);
        }
        self.draw_card_drag_hud(g);
        if let Some((at, prog)) = self.touch_ring {
            let r = (18.0 + 14.0 * prog) * s;
            g.arc(at, r, 0.0, std::f64::consts::TAU * prog, 3.0 * s, a(t.accent, 0.9));
        }
        if let Some(f) = self.stats {
            let text = format!("cpu {:.2} ms avg  {:.2} max  {:.0} fps", f.0, f.1, f.2);
            g.fill(&R::new(10.0 * s, 10.0 * s, 330.0 * s, 26.0 * s), 6.0 * s, a(t.bg, 0.85));
            g.text(&text, Font::Mono, px * 0.9, 20.0 * s, 15.0 * s, 400.0 * s, Align::Left, t.ok);
        }
    }

    /// Subtle edge chevrons for jumping between Home and populated Left/Right off-screen widget wings.
    fn draw_wing_tabs(&mut self, g: &mut Gfx) {
        if self.palette.open || self.menu.open {
            return;
        }
        let has_l = self.cfg.widgets.iter().any(|w| w.side == orbit_core::Side::Left);
        let has_r = self.cfg.widgets.iter().any(|w| w.side == orbit_core::Side::Right);
        if !has_l && !has_r {
            return;
        }
        let (s, t, vp, pw) = (self.s, self.theme_now(), self.vp, self.world.bounds.w.max(1.0));
        let dx = self.cam.c.x - self.cam.home().0.x;
        let on_left = dx < -pw * 0.45;
        let on_right = dx > pw * 0.45;
        let (w, h) = (26.0 * s, 56.0 * s);
        let cy = vp.center().y - h * 0.5;
        let tab = |g: &mut Gfx, hits: &mut Vec<Hit>, r: R, ch: &str, act: Action, ptr: orbit_core::V2| {
            let hi = r.contains(ptr);
            g.fill(&r, 10.0 * s, a(t.card, if hi { 0.92 } else { 0.55 }));
            g.stroke(&r, 10.0 * s, s, a(if hi { t.accent } else { t.border }, if hi { 0.85 } else { 0.45 }));
            g.text(ch, Font::Bold, 20.0 * s, r.center().x, r.center().y - 14.5 * s, r.w, Align::Center, if hi { t.accent } else { t.text2 });
            hits.push(Hit { rect: r, act, thing: None });
        };
        if on_right {
            tab(g, &mut self.hud_hits, R::new(8.0 * s, cy, w, h), "‹", Action::Home, self.pointer);
        } else if has_l && !on_left {
            tab(g, &mut self.hud_hits, R::new(8.0 * s, cy, w, h), "‹", Action::Wing(orbit_core::Side::Left), self.pointer);
        }
        if on_left {
            tab(g, &mut self.hud_hits, R::new(vp.w - w - 8.0 * s, cy, w, h), "›", Action::Home, self.pointer);
        } else if has_r && !on_right {
            tab(g, &mut self.hud_hits, R::new(vp.w - w - 8.0 * s, cy, w, h), "›", Action::Wing(orbit_core::Side::Right), self.pointer);
        }
    }

    fn switcher_label(&mut self, g: &mut Gfx, hwnd: isize) {
        let (s, t, vp) = (self.s, self.theme_now(), self.vp);
        let Some((title, app)) =
            self.world.windows().find(|w| w.1.hwnd == hwnd).map(|(_, w)| (w.title.clone(), w.app.to_string()))
        else {
            return;
        };
        let px = 20.0 * s;
        let w = g.text_width(&title, Font::Bold, px).max(g.text_width(&app, Font::Body, px * 0.7)).max(200.0 * s).min(vp.w * 0.6) + 48.0 * s;
        let r = R::new((vp.w - w) / 2.0, 22.0 * s, w, 66.0 * s);
        g.fill(&r, 14.0 * s, a(t.card, 0.96));
        g.stroke(&r, 14.0 * s, 1.5 * s, a(t.accent, 0.8));
        g.text(&title, Font::Bold, px, vp.w / 2.0, r.y + 9.0 * s, w - 40.0 * s, Align::Center, t.text);
        let (note, ink) = if self.staying { ("Release Alt to stay here", t.accent) } else { (app.as_str(), t.text2) };
        g.text(note, Font::Body, px * 0.7, vp.w / 2.0, r.y + 38.0 * s, w - 40.0 * s, Align::Center, ink);
    }

    fn draw_palette(&mut self, g: &mut Gfx) {
        let (s, t, vp) = (self.s, self.theme_now(), self.vp);
        let k = self.palette.show.x.clamp(0.0, 1.0);
        let (w, row) = ((vp.w * 0.42).clamp(420.0 * s, 760.0 * s).min(vp.w - 20.0 * s), 46.0 * s);
        let head = 60.0 * s;
        let n = self.palette.found.len();
        let empty_hint = n == 0;
        let h = head + if empty_hint { row } else { row * n as f64 } + 10.0 * s;
        let r = R::new((vp.w - w) / 2.0, vp.h * 0.16 - 14.0 * s * (1.0 - k), w, h);
        g.fill(&r, 14.0 * s, a(t.card, 0.98 * k));
        g.stroke(&r, 14.0 * s, 1.2 * s, a(t.accent, 0.55 * k));

        let px = 22.0 * s;
        let (x, y) = (r.x + 20.0 * s, r.y + head / 2.0 - px * 0.68);
        let text = self.palette.text.clone();
        let tw = if text.is_empty() {
            g.text("Search windows, apps, games, files, commands", Font::Body, px * 0.8, x + 6.0 * s, y + px * 0.12, w - 40.0 * s, Align::Left, a(t.muted, k));
            0.0
        } else {
            g.text(&text, Font::Body, px, x, y, w - 46.0 * s, Align::Left, a(t.text, k))
        };
        g.fill(&R::new(x + tw + 1.5 * s, y + px * 0.12, 2.0 * s, px * 1.15), 0.0, a(t.accent, k));
        g.fill(&R::new(r.x, r.y + head, w, s), 0.0, a(t.border, 0.6 * k));

        if empty_hint {
            let hint = if text.trim().is_empty() {
                "pin <anything>   ·   left / right <app>   ·   group <name>   ·   motion, alt+tab, theme, #rrggbb"
            } else {
                "No matches"
            };
            g.text(hint, Font::Body, 13.0 * s, x, r.y + head + 15.0 * s, w - 40.0 * s, Align::Left, a(t.muted, k));
        }
        for i in 0..n.min(palette::MAX) {
            let f = &self.palette.found[i];
            let rr = R::new(r.x + 6.0 * s, r.y + head + 5.0 * s + i as f64 * row, w - 12.0 * s, row);
            if i == self.palette.sel {
                g.fill(&rr, 9.0 * s, a(t.accent, 0.16 * k));
            }
            let mut tx = rr.x + 14.0 * s;
            if let Some(ImgSrc::Glyph(ch)) = f.icon {
                let px = 21.0 * s;
                g.text(ch.encode_utf8(&mut [0; 4]), Font::Icon, px, tx + 14.0 * s, rr.center().y - px * 0.5, 60.0 * s, Align::Center, a(t.accent, k));
            } else if let Some((img, fade)) = f.icon.as_ref().and_then(|i| self.assets.image(i, 28.0 * s)) {
                g.draw_image(img, &R::new(tx, rr.y + 9.0 * s, 28.0 * s, 28.0 * s), 4.0 * s, fade * k as f32);
            }
            tx += 40.0 * s;
            let kw = g.text(f.kind, Font::Body, 12.0 * s, rr.right() - 14.0 * s, rr.y + 15.0 * s, 90.0 * s, Align::Right, a(t.muted, k));
            let room = rr.right() - tx - kw - 34.0 * s;
            let used = g.text(&f.title, Font::Body, 15.5 * s, tx, rr.y + 12.0 * s, room, Align::Left, a(t.text, k));
            let left = room - used - 14.0 * s;
            if left > 60.0 * s {
                g.text(&f.sub, Font::Body, 12.5 * s, tx + used + 14.0 * s, rr.y + 15.5 * s, left, Align::Left, a(t.muted, k));
            }
            self.hud_hits.push(Hit { rect: rr, act: f.act.clone(), thing: None });
        }
        // Clicks on the panel itself must not reach the map.
        self.hud_hits.insert(0, Hit { rect: r, act: Action::Search, thing: None });
    }
}
