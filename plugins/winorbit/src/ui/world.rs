//! What is on the map and where, with springs on everything that can move.
use std::sync::Arc;

use orbit_core::layout::{self, arrange, TITLE_H};
use orbit_core::{Config, Dock, Spring, SpringRect, Target, View, R};

use super::places::{self, Place};
use super::{ago, bytes, plural};
use crate::data::files::Recent;
use crate::data::loader::{App, ImgSrc};
use crate::data::steam::{launch_url, Game, Library};
use crate::sys::windows::Win;

/// Identity of anything that can be pointed at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Thing {
    Hub,
    Cluster(Arc<str>),
    Window(isize),
    App(Arc<str>),
    Folder(Arc<str>),
    File(Arc<str>),
    Game(u32),
    /// A group of games.
    Shelf(Arc<str>),
    Link(Target),
    /// An app that lives beside home, by its launch command.
    Dock(Arc<str>),
}

#[derive(Clone)]
pub enum Body {
    Window(Win),
    App { runs: u32, running: Option<isize> },
    Folder,
    File { size: u64 },
    Game(Game),
    Link,
}

#[derive(Clone)]
pub struct Spec {
    pub thing: Thing,
    pub title: String,
    pub sub: String,
    pub icon: Option<ImgSrc>,
    pub body: Body,
    /// Shelf it stands on. A game can be on several.
    pub shelf: Option<Arc<str>>,
}

pub struct Item {
    pub spec: Spec,
    pub place: SpringRect,
    pub goal: R,
    pub show: Spring,
    delay: f64,
    leaving: bool,
    /// 1 when it matches the palette query, fading to 0 when it does not.
    pub lit: Spring,
    pub lit_goal: f64,
}

/// A titled group inside a cluster.
pub struct Shelf {
    pub id: Arc<str>,
    pub title: String,
    pub count: usize,
    pub place: SpringRect,
    pub goal: R,
}

pub struct Cluster {
    pub id: Arc<str>,
    pub title: String,
    pub note: String,
    pub place: SpringRect,
    pub goal: R,
    pub shelves: Vec<Shelf>,
    pub items: Vec<Item>,
}

#[derive(Default)]
pub struct Sources {
    pub windows: Vec<Win>,
    pub apps: Vec<App>,
    pub library: Library,
    pub recents: Vec<Recent>,
}

/// Block id of the hub; the clusters use their own.
pub const HUB: &str = "hub";

pub struct World {
    pub hub: SpringRect,
    hub_goal: R,
    pub clusters: Vec<Cluster>,
    pub bounds: R,
    aspect: f64,
    home: String,
    /// A block being moved or resized by the user, and where it is now.
    pub held: Option<(Arc<str>, R)>,
    /// Stiffness of everything moving into place.
    pub pace: f64,
}

/// Prefix of the shell address of an installed app.
pub const APPS_FOLDER: &str = r"shell:AppsFolder\";

/// Fraction of a window card's height used by its caption.
pub const CAPTION: f64 = 0.105;

/// Where the live preview sits inside a window's cell. Linear in the cell, so the camera can
/// be placed such that the preview covers the real window exactly.
pub fn preview_rect(cell: R, win: &Win) -> R {
    let cap = cell.h * CAPTION;
    let area = R::new(cell.x, cell.y + cap, cell.w, cell.h - cap);
    area.fit((win.rect.w / win.rect.h).clamp(0.3, 4.0))
}

impl World {
    pub fn new(aspect: f64) -> Self {
        Self { hub: SpringRect::default(), hub_goal: R::default(), clusters: vec![], bounds: R::default(), aspect, home: crate::sys::shell::home(), held: None, pace: 13.0 }
    }

    pub fn set_aspect(&mut self, aspect: f64) {
        self.aspect = aspect;
    }

    /// Rebuilds goals from the data; what is on screen springs towards them.
    pub fn sync(&mut self, cfg: &Config, src: &Sources, now: i64) {
        let mut want: Vec<(Arc<str>, String, String, Vec<Spec>)> = vec![];
        want.push(("windows".into(), "Windows".into(), windows_note(src), src.windows.iter().map(window_spec).collect()));
        for d in &cfg.docks {
            let id = format!("dock:{}:{}", d.side.label(), d.command);
            want.push((id.into(), d.title.clone(), String::new(), vec![dock_spec(d, src)]));
        }
        let fixed = places::places(&self.home).iter().map(place_spec).collect();
        want.push(("places".into(), "Places".into(), String::new(), fixed));
        let pins = |group: Option<&str>| -> Vec<Spec> {
            cfg.pins.iter().filter(|p| p.group.as_deref() == group).map(|p| pin_spec(&p.title, &p.target, src)).collect()
        };
        let pinned = pins(None);
        want.push(("pinned".into(), "Pinned".into(), plural(pinned.len(), "place"), pinned));
        for g in &cfg.groups {
            let items = pins(Some(g));
            want.push((format!("group:{g}").into(), g.clone(), plural(items.len(), "item"), items));
        }
        if !src.apps.is_empty() {
            let running = src.apps.iter().filter(|a| running(a, &src.windows).is_some()).count();
            let note = format!("{} installed · {running} running", src.apps.len());
            want.push(("apps".into(), "Apps".into(), note, src.apps.iter().map(|x| app_spec(x, &src.windows, now)).collect()));
        }
        let lib = &src.library;
        if !lib.games.is_empty() {
            let shelf = |(i, s): (usize, &crate::data::steam::Shelf)| {
                let id: Arc<str> = format!("{i}:{}", s.title).into();
                s.games.iter().map(|&g| game_spec(&lib.games[g], id.clone(), now)).collect::<Vec<_>>()
            };
            let specs = lib.shelves.iter().enumerate().flat_map(shelf).collect();
            want.push(("games".into(), "Games".into(), games_note(lib, now), specs));
        }
        let pages = places::settings_pages().iter().map(place_spec).collect();
        want.push(("settings".into(), "Windows settings".into(), String::new(), pages));
        if !src.recents.is_empty() {
            let today = src.recents.iter().filter(|r| now - r.at < 86400).count();
            let specs = src.recents.iter().map(|r| recent_spec(r, now)).collect();
            want.push(("recent".into(), "Recent".into(), format!("{today} changed today"), specs));
        }

        let ids: Vec<(&str, usize)> = want.iter().map(|w| (&*w.0, w.3.len())).collect();
        let plan = arrange(cfg.view, self.aspect, &ids);
        self.bounds = plan.world;
        let held = self.held.clone();
        let placed = |id: &str, r: R| match &held {
            Some((h, to)) if **h == *id => *to,
            _ => cfg.place_of(id).unwrap_or(r),
        };
        self.hub_goal = placed(HUB, plan.hub);
        if self.hub.get().w == 0.0 {
            self.hub = SpringRect::at(plan.hub);
        }
        let mut old = std::mem::take(&mut self.clusters);
        for ((id, title, note, specs), goal) in want.into_iter().zip(plan.clusters) {
            let goal = placed(&id, goal);
            let mut c = match old.iter().position(|c| c.id == id) {
                Some(i) => old.swap_remove(i),
                None => Cluster { id, title: String::new(), note: String::new(), place: SpringRect::at(goal), goal, shelves: vec![], items: vec![] },
            };
            (c.title, c.note, c.goal) = (title, note, goal);
            c.sync_items(specs, cfg.view);
            self.clusters.push(c);
        }
    }

    /// Moves a block without laying it out again. `glide` lets it spring there.
    pub fn carry(&mut self, id: &str, to: R, glide: bool) {
        let shift = |goal: &mut R, place: &mut SpringRect, dx: f64, dy: f64| {
            let by = |r: R| R::new(r.x + dx, r.y + dy, r.w, r.h);
            *goal = by(*goal);
            if !glide {
                *place = SpringRect::at(by(place.get()));
            }
        };
        if id == HUB {
            let (dx, dy) = (to.x - self.hub_goal.x, to.y - self.hub_goal.y);
            shift(&mut self.hub_goal, &mut self.hub, dx, dy);
        } else if let Some(c) = self.clusters.iter_mut().find(|c| &*c.id == id) {
            let (dx, dy) = (to.x - c.goal.x, to.y - c.goal.y);
            shift(&mut c.goal, &mut c.place, dx, dy);
            c.shelves.iter_mut().for_each(|s| shift(&mut s.goal, &mut s.place, dx, dy));
            c.items.iter_mut().for_each(|i| shift(&mut i.goal, &mut i.place, dx, dy));
        }
    }

    /// Every block with where it belongs: the hub and the clusters.
    pub fn blocks(&self) -> impl Iterator<Item = (&str, R)> {
        std::iter::once((HUB, self.hub_goal)).chain(self.clusters.iter().map(|c| (&*c.id, c.goal)))
    }

    /// Puts everything at its goal immediately (used while the map is hidden).
    pub fn snap(&mut self) {
        self.hub = SpringRect::at(self.hub_goal);
        for c in &mut self.clusters {
            c.place = SpringRect::at(c.goal);
            c.items.retain(|i| !i.leaving);
            for s in &mut c.shelves {
                s.place = SpringRect::at(s.goal);
            }
            for i in &mut c.items {
                i.place = SpringRect::at(i.goal);
                (i.show, i.delay) = (Spring::at(1.0), 0.0);
            }
        }
    }

    pub fn step(&mut self, dt: f64) -> bool {
        let pace = self.pace;
        let mut moving = self.hub.settle(self.hub_goal, pace, dt);
        for c in &mut self.clusters {
            moving |= c.place.settle(c.goal, pace, dt);
            for s in &mut c.shelves {
                moving |= s.place.settle(s.goal, pace, dt);
            }
            for i in &mut c.items {
                moving |= i.place.settle(i.goal, pace, dt);
                moving |= i.lit.settle(i.lit_goal, 18.0, dt, 0.004);
                if i.delay > 0.0 {
                    i.delay -= dt;
                    moving = true;
                } else {
                    moving |= i.show.settle(if i.leaving { 0.0 } else { 1.0 }, 16.0, dt, 0.004);
                }
            }
            c.items.retain(|i| !(i.leaving && i.show.x < 0.01));
        }
        moving
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.clusters.iter().flat_map(|c| &c.items).filter(|i| !i.leaving)
    }

    pub fn windows(&self) -> impl Iterator<Item = (&Item, &Win)> {
        self.items().filter_map(|i| match (&i.spec.thing, &i.spec.body) {
            (Thing::Window(_), Body::Window(w)) => Some((i, w)),
            _ => None,
        })
    }

    /// The place beside home that currently shows this window.
    pub fn dock_of(&self, hwnd: isize) -> Option<(&Item, &Win)> {
        self.items().find_map(|i| match (&i.spec.thing, &i.spec.body) {
            (Thing::Dock(_), Body::Window(w)) if w.hwnd == hwnd => Some((i, w)),
            _ => None,
        })
    }

    /// Goal rect of a window's live preview, in world units.
    pub fn window_preview(&self, hwnd: isize) -> Option<(R, &Win)> {
        self.windows().find(|(_, w)| w.hwnd == hwnd).map(|(i, w)| (preview_rect(i.goal, w), w))
    }

    pub fn cluster_rect(&self, id: &str) -> Option<R> {
        self.clusters.iter().find(|c| &*c.id == id).map(|c| c.goal)
    }

    pub fn rect_of(&self, t: &Thing) -> Option<R> {
        match t {
            Thing::Hub => Some(self.hub_goal),
            Thing::Cluster(id) => self.cluster_rect(id),
            Thing::Shelf(id) => self.clusters.iter().flat_map(|c| &c.shelves).find(|s| s.id == *id).map(|s| s.goal),
            _ => self.items().find(|i| i.spec.thing == *t).map(|i| i.goal),
        }
    }

    pub fn light(&mut self, on: impl Fn(&Spec) -> bool) {
        for i in self.clusters.iter_mut().flat_map(|c| &mut c.items) {
            i.lit_goal = on(&i.spec) as u8 as f64;
        }
    }
}

impl Cluster {
    fn sync_items(&mut self, specs: Vec<Spec>, view: View) {
        let g = self.goal;
        let area = R::new(g.x + 12.0, g.y + TITLE_H + 4.0, g.w - 24.0, g.h - TITLE_H - 16.0);
        let n = specs.len();
        let cells = match &*self.id {
            "windows" => layout::wide_grid(n, area, 1.6, 12.0, 520.0, 1.35),
            "apps" if view != View::Spectra => layout::tiered(n, area, 7.0),
            "apps" => layout::grid(n, area, 0.95, 7.0, 90.0),
            "games" => self.arrange_shelves(&specs, area),
            "places" => layout::wide_grid(n, area, 1.0, 5.0, 90.0, 1.4),
            "settings" => layout::wide_grid(n, area, 1.25, 6.0, 90.0, 1.3),
            _ if self.is_dock() => vec![g.inset(8.0)],
            "recent" => layout::wide_grid(n, area, 3.4, 6.0, area.w, 1.8),
            _ => layout::wide_grid(n, area, 1.5, 10.0, 300.0, 1.3),
        };
        for i in &mut self.items {
            i.leaving = true;
        }
        let first = self.items.is_empty();
        let mut next = Vec::with_capacity(n);
        for (k, (spec, goal)) in specs.into_iter().zip(cells).enumerate() {
            match self.items.iter().position(|i| i.spec.thing == spec.thing && i.spec.shelf == spec.shelf) {
                Some(p) => {
                    let mut i = self.items.swap_remove(p);
                    (i.spec, i.goal, i.leaving) = (spec, goal, false);
                    next.push(i);
                }
                None => next.push(Item {
                    spec,
                    place: SpringRect::at(goal),
                    goal,
                    show: Spring::at(0.0),
                    delay: if first { (k as f64 * 0.012).min(0.35) } else { 0.0 },
                    leaving: false,
                    lit: Spring::at(1.0),
                    lit_goal: 1.0,
                }),
            }
        }
        next.append(&mut self.items); // still fading out
        self.items = next;
    }

    pub fn is_dock(&self) -> bool {
        self.id.starts_with("dock:")
    }

    /// Lays out the shelves and returns a cell for every item. Items come sorted by shelf.
    fn arrange_shelves(&mut self, specs: &[Spec], area: R) -> Vec<R> {
        let groups: Vec<&[Spec]> = specs.chunk_by(|a, b| a.shelf == b.shelf).collect();
        let counts: Vec<usize> = groups.iter().map(|g| g.len()).collect();
        let rects = layout::shelves(&counts, area, 9.0);
        let old = std::mem::take(&mut self.shelves);
        let mut cells = Vec::with_capacity(specs.len());
        for (g, goal) in groups.iter().zip(rects) {
            let id = g[0].shelf.clone().unwrap_or_default();
            let place = old.iter().find(|s| s.id == id).map_or(SpringRect::at(goal), |s| s.place);
            let title = id.split_once(':').map_or(&*id, |p| p.1).to_string();
            self.shelves.push(Shelf { id, title, count: g.len(), place, goal });
            let body = layout::shelf_body(goal);
            cells.extend(layout::grid(g.len(), body, layout::COVER, body.w * 0.012, body.h * layout::COVER));
        }
        cells
    }
}

fn windows_note(src: &Sources) -> String {
    let min = src.windows.iter().filter(|w| w.minimized).count();
    match (src.windows.len(), min) {
        (0, _) => "nothing open".into(),
        (n, 0) => format!("{n} open"),
        (n, m) => format!("{n} open · {m} minimised"),
    }
}

fn games_note(lib: &Library, now: i64) -> String {
    let size: u64 = lib.games.iter().map(|g| g.bytes).sum();
    let installed = lib.games.iter().filter(|g| g.installed()).count();
    let mut s = format!("{} games · {installed} installed, {}", lib.games.len(), bytes(size));
    if let Some(g) = lib.games.first().filter(|g| g.last_played > 0) {
        s += &format!(" · {} {}", g.name, ago(now, g.last_played));
    }
    s
}

fn window_spec(w: &Win) -> Spec {
    Spec {
        thing: Thing::Window(w.hwnd),
        title: w.title.clone(),
        sub: w.app.to_string(),
        icon: Some(ImgSrc::Icon(w.exe.clone())),
        body: Body::Window(w.clone()),
        shelf: None,
    }
}

/// Most recently used window that belongs to an installed app.
fn running(app: &App, wins: &[Win]) -> Option<isize> {
    let id = app.id.to_lowercase();
    let exe = id.ends_with(".exe").then(|| id.rsplit('\\').next().unwrap_or(&id).to_string());
    // Packaged apps: "Name_hash!Entry" runs from "...\WindowsApps\Name_version__hash\".
    let package = id.split_once('!').and_then(|(f, _)| f.rsplit_once('_')).map(|(n, _)| format!(r"\windowsapps\{n}_"));
    wins.iter()
        .find(|w| {
            let path = w.exe.to_lowercase();
            match (&exe, &package) {
                (Some(e), _) => path.ends_with(&format!(r"\{e}")),
                (_, Some(p)) => path.contains(p.as_str()),
                _ => w.app.eq_ignore_ascii_case(&app.name),
            }
        })
        .map(|w| w.hwnd)
}

fn app_spec(x: &App, wins: &[Win], now: i64) -> Spec {
    let running = running(x, wins);
    let sub = match (running, x.runs) {
        (Some(_), _) => "running".into(),
        (None, 0) => "not used yet".into(),
        (None, n) => format!("{} · {}", ago(now, x.last), plural(n as usize, "launch").replace("launchs", "launches")),
    };
    Spec {
        thing: Thing::App(x.id.clone()),
        title: x.name.clone(),
        sub,
        icon: Some(app_icon(&x.id)),
        body: Body::App { runs: x.runs, running },
        shelf: None,
    }
}

fn game_spec(g: &Game, shelf: Arc<str>, now: i64) -> Spec {
    let mut sub = match g.last_played {
        0 => "never played".into(),
        t if g.minutes < 60 => ago(now, t),
        t => format!("{} · {} h", ago(now, t), g.minutes / 60),
    };
    if !g.installed() {
        sub = format!("not installed · {sub}");
    }
    let icon = g.cover.clone().map(ImgSrc::File);
    Spec { thing: Thing::Game(g.id), title: g.name.clone(), sub, icon, body: Body::Game(g.clone()), shelf: Some(shelf) }
}

fn recent_spec(r: &Recent, now: i64) -> Spec {
    let p = r.path.clone();
    let name = p.rsplit('\\').next().unwrap_or(&p).to_string();
    Spec {
        thing: if r.is_dir { Thing::Folder(p.clone()) } else { Thing::File(p.clone()) },
        title: name,
        sub: ago(now, r.at),
        icon: Some(ImgSrc::Icon(p)),
        body: if r.is_dir { Body::Folder } else { Body::File { size: r.size } },
        shelf: None,
    }
}

/// What a pin points at, for matching a hovered card back to its pin.
pub fn pin_thing(target: &Target) -> Thing {
    match target {
        Target::Folder { path } => Thing::Folder(path.as_str().into()),
        t => Thing::Link(t.clone()),
    }
}

fn place_spec(p: &Place) -> Spec {
    Spec {
        thing: pin_thing(&p.target),
        title: p.title.into(),
        sub: p.words.into(),
        icon: Some(p.icon.clone()),
        body: if matches!(p.target, Target::Folder { .. }) { Body::Folder } else { Body::Link },
        shelf: None,
    }
}

/// The window an always-visible app shows: its most recently used one.
pub fn dock_window<'a>(command: &str, apps: &[App], wins: &'a [Win]) -> Option<&'a Win> {
    match command.strip_prefix(APPS_FOLDER) {
        Some(id) => {
            let hwnd = running(apps.iter().find(|a| &*a.id == id)?, wins)?;
            wins.iter().find(|w| w.hwnd == hwnd)
        }
        None => wins.iter().find(|w| w.exe.eq_ignore_ascii_case(command)),
    }
}

/// How to start the app a window belongs to. Installed apps are preferred over the bare exe,
/// because packaged ones cannot be started by path.
pub fn command_for(w: &Win, apps: &[App]) -> String {
    let app = apps.iter().find(|a| running(a, std::slice::from_ref(w)).is_some());
    app.map_or_else(|| w.exe.to_string(), |a| format!("{APPS_FOLDER}{}", a.id))
}

fn dock_spec(d: &Dock, src: &Sources) -> Spec {
    let win = dock_window(&d.command, &src.apps, &src.windows);
    Spec {
        thing: Thing::Dock(d.command.as_str().into()),
        title: win.map_or(&d.title, |w| &w.title).clone(),
        sub: "not running · click to start".into(),
        icon: Some(ImgSrc::Icon(d.command.as_str().into())),
        body: win.map_or(Body::Link, |w| Body::Window(w.clone())),
        shelf: None,
    }
}

fn pin_spec(title: &str, target: &Target, src: &Sources) -> Spec {
    let (sub, icon, body) = match target {
        Target::Folder { path } => (path.clone(), Some(ImgSrc::Icon(path.as_str().into())), Body::Folder),
        Target::Open { command, .. } => {
            let game = src.library.games.iter().find(|g| command.starts_with("steam:") && launch_url(g.id) == *command);
            let command: Arc<str> = command.as_str().into();
            let icon = match game {
                Some(g) => g.cover.clone().map(ImgSrc::File),
                None if command.starts_with("ms-settings:") => Some(ImgSrc::Glyph('\u{E713}')),
                None if command.contains(":\\") || command.starts_with("shell:") => Some(ImgSrc::Icon(command.clone())),
                None => Some(ImgSrc::Handler(command.clone())),
            };
            let sub = match (game, command.strip_prefix(APPS_FOLDER)) {
                (Some(_), _) => "Steam game".to_string(),
                (_, Some(_)) => "app".into(),
                _ => command.to_string(),
            };
            (sub, icon, Body::Link)
        }
        Target::PowerToys => {
            let app = src.apps.iter().find(|a| a.name.starts_with("PowerToys"));
            ("Win+Alt+Space".into(), app.map(|a| app_icon(&a.id)), Body::Link)
        }
    };
    Spec { thing: pin_thing(target), title: title.into(), sub, icon, body, shelf: None }
}

fn app_icon(id: &str) -> ImgSrc {
    ImgSrc::Icon(format!("{APPS_FOLDER}{id}").into())
}
