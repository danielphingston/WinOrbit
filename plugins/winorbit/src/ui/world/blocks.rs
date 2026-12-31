//! Every block on the map, each described in one place: its name, its seat in the views, how it
//! is filled, and its cards. To add one, write a function like those below and call it in
//! [`all`]. Placing, moving, resizing, zooming and searching follow from that. A block with new
//! data also needs a field in [`Sources`] and a job in `data/loader.rs`, and cards with a look of
//! their own a [`super::Body`].
use std::sync::Arc;

use orbit_core::layout::{Ask, Cards, Seat};
use orbit_core::{Config, Dock, View, Widget};

use super::specs::{app_spec, by_workspace, dock_spec, game_spec, pin_spec, place_spec, recent_spec, running, window_spec};
use super::{Sources, Spec};
use crate::data::steam::Shelf;
use crate::ui::places;
use crate::ui::{ago, bytes, plural};

/// The one block other code goes to by name.
pub const WINDOWS: &str = "windows";
pub const GAMES: &str = "games";

pub(super) struct Block {
    /// Kept in the user's settings with the block's own place, so it must never change.
    pub id: Arc<str>,
    pub title: String,
    /// Small text at the right of the title.
    pub note: String,
    /// Shown while it has no cards.
    pub hint: &'static str,
    pub ask: Ask,
    pub fill: Fill,
    pub specs: Vec<Spec>,
    /// Not shown, but found by the search.
    pub away: Vec<Spec>,
}

/// How the cards share the block's area.
#[derive(Clone, Copy, PartialEq)]
pub enum Fill {
    /// Equal cells of this width by height, which may grow `stretch` times wider.
    Grid { aspect: f64, gap: f64, max_w: f64, stretch: f64 },
    /// The first row large, the rest small.
    Tiered { gap: f64 },
    /// Groups by [`Spec::shelf`], which the cards come sorted by.
    Shelves(Cards),
    /// One card without a frame around it.
    Single,
    /// An extensible interactive Home widget drawn via [`crate::ui::widgets::HomeWidget`].
    Widget,
}

impl Block {
    fn new(id: impl Into<Arc<str>>, title: &str, seat: Seat, specs: Vec<Spec>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            note: String::new(),
            hint: "Click + or drag apps & folders here",
            ask: Ask { seat, weight: if specs.len() > 6 { 0.95 } else { 0.8 } },
            fill: Fill::Grid { aspect: 1.5, gap: 10.0, max_w: 300.0, stretch: 1.3 },
            specs,
            away: vec![],
        }
    }

    fn note(self, note: String) -> Self {
        Self { note, ..self }
    }

    /// Its share of the space next to others. Otherwise that follows from the number of cards.
    fn weight(mut self, weight: f64) -> Self {
        self.ask.weight = weight;
        self
    }

    fn fill(self, fill: Fill) -> Self {
        Self { fill, ..self }
    }

    fn grid(self, aspect: f64, gap: f64, max_w: f64, stretch: f64) -> Self {
        self.fill(Fill::Grid { aspect, gap, max_w, stretch })
    }
}

/// What the blocks are made from.
struct Data<'a> {
    cfg: &'a Config,
    src: &'a Sources,
    home: &'a str,
    now: i64,
}

/// In the order in which they claim their places.
pub(super) fn all(cfg: &Config, src: &Sources, home: &str, now: i64) -> Vec<Block> {
    let d = Data { cfg, src, home, now };
    let mut v = vec![windows(&d)];
    v.extend(cfg.docks.iter().map(|x| dock(&d, x)));
    v.extend(cfg.widgets.iter().map(widget));
    v.extend([places(&d), pinned(&d)]);
    v.extend(cfg.groups.iter().map(|g| group(&d, g)));
    v.extend(apps(&d));
    v.extend(games(&d));
    v.push(settings());
    v.extend(recent(&d));
    v
}

fn windows(d: &Data) -> Block {
    let all = &d.src.windows;
    let note = match (all.len(), all.iter().filter(|w| w.minimized).count()) {
        (0, _) => "nothing open".into(),
        (n, 0) => format!("{n} open"),
        (n, m) => format!("{n} open · {m} minimised"),
    };
    let here = all.iter().filter_map(|w| w.space.as_ref()).find(|s| s.shown);
    let note = here.map_or(note.clone(), |s| format!("{note} · on {}", s.name));
    let block = |specs| Block::new(WINDOWS, "Windows", Seat::Middle, specs).note(note);
    let b = match by_workspace(all) {
        Some(specs) => {
            let screen = all.iter().find_map(|w| w.space.as_ref()).map_or(1.78, |s| s.screen.w / s.screen.h);
            block(specs).fill(Fill::Shelves(Cards::Screens(screen)))
        }
        None => block(all.iter().map(window_spec).collect()).grid(1.6, 12.0, 520.0, 1.35),
    };
    Block { hint: "Windows you open appear here", ..b }
}

/// An app that always lives beside home.
fn dock(d: &Data, x: &Dock) -> Block {
    let id = format!("dock:{}:{}", x.side.label(), x.command);
    Block::new(id, &x.title, Seat::Dock(x.side), vec![dock_spec(x, d.src)]).weight(1.0).fill(Fill::Single)
}

/// An extensible special widget (sticky note, to-do list, etc.) in the off-screen Left or Right wing outside Home.
fn widget(w: &Widget) -> Block {
    let impl_ = crate::ui::widgets::get(&w.kind);
    Block::new(format!("widget:{}", w.id), &w.title, Seat::Wing(w.side), vec![])
        .note(impl_.note(w))
        .weight(impl_.weight())
        .fill(Fill::Widget)
}

fn places(d: &Data) -> Block {
    let specs = places::places(d.home).iter().map(place_spec).collect();
    Block::new("places", "Places", Seat::LeftCorner, specs).grid(1.0, 5.0, 90.0, 1.4)
}

fn pins(d: &Data, group: Option<&str>) -> Vec<Spec> {
    let these = d.cfg.pins.iter().filter(|p| p.group.as_deref() == group);
    these.map(|p| pin_spec(&p.title, &p.target, d.src)).collect()
}

fn pinned(d: &Data) -> Block {
    let specs = pins(d, None);
    let note = plural(specs.len(), "place");
    Block::new("pinned", "Pinned", Seat::Left, specs).note(note)
}

/// A group of pins made by the user.
fn group(d: &Data, name: &str) -> Block {
    let specs = pins(d, Some(name));
    let note = plural(specs.len(), "item");
    Block::new(format!("group:{name}"), name, Seat::Left, specs).note(note)
}

fn apps(d: &Data) -> Option<Block> {
    let (all, wins) = (&d.src.apps, &d.src.windows);
    let active = all.iter().filter(|a| running(a, wins).is_some()).count();
    let b = Block::new("apps", "Apps", Seat::LeftTop, all.iter().map(|x| app_spec(x, wins, d.now)).collect())
        .note(format!("{} installed · {active} running", all.len()))
        .weight(1.1);
    // Spectra's bands are too low for a row of large ones.
    let b = if d.cfg.view == View::Spectra { b.grid(0.95, 7.0, 90.0, 1.0) } else { b.fill(Fill::Tiered { gap: 7.0 }) };
    (!all.is_empty()).then_some(b)
}

fn games(d: &Data) -> Option<Block> {
    let lib = &d.src.library;
    let last = lib.games.first()?;
    // The number stays that of the whole list, so that hiding one does not make the others new.
    let shelf = |(i, s): (usize, &Shelf)| {
        let id: Arc<str> = format!("{i}:{}", s.title).into();
        s.games.iter().map(|&g| game_spec(&lib.games[g], id.clone(), d.now)).collect::<Vec<_>>()
    };
    let size: u64 = lib.games.iter().map(|g| g.bytes).sum();
    let installed = lib.games.iter().filter(|g| g.installed()).count();
    let mut note = format!("{} games · {installed} installed, {}", lib.games.len(), bytes(size));
    if last.last_played > 0 {
        note += &format!(" · {} {}", last.name, ago(d.now, last.last_played));
    }
    let (shown, away): (Vec<_>, Vec<_>) = lib.shelves.iter().enumerate().partition(|(_, s)| d.cfg.shows_games(&s.title));
    let specs = shown.into_iter().flat_map(shelf).collect();
    let away = away.into_iter().flat_map(shelf).collect();
    let b = Block { hint: "All sets are hidden. Right-click to show one", away, ..Block::new(GAMES, "Games", Seat::Right, specs) };
    Some(b.note(note).weight(1.9).fill(Fill::Shelves(Cards::Covers)))
}

fn settings() -> Block {
    let specs = places::settings_pages().iter().map(place_spec).collect();
    Block::new("settings", "Windows settings", Seat::Right, specs).weight(0.75).grid(1.25, 6.0, 90.0, 1.3)
}

fn recent(d: &Data) -> Option<Block> {
    let all = &d.src.recents;
    let today = all.iter().filter(|r| d.now - r.at < 86400).count();
    let b = Block::new("recent", "Recent", Seat::RightCorner, all.iter().map(|r| recent_spec(r, d.now)).collect());
    (!all.is_empty()).then(|| b.note(format!("{today} changed today")).grid(3.4, 6.0, f64::MAX, 1.8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_stay_the_same_and_are_unique() {
        // Settings of earlier versions name blocks by these.
        let cfg = Config { groups: vec!["dev".into()], ..Default::default() };
        let ids: Vec<_> = all(&cfg, &Sources::default(), r"C:\Users\x", 0).into_iter().map(|b| b.id).collect();
        assert_eq!(ids.iter().map(|i| &**i).collect::<Vec<_>>(), ["windows", "places", "pinned", "group:dev", "settings"]);
    }
}
