//! Owns the world, camera and data, and turns them into frames.
use std::hash::{Hash, Hasher};
use std::collections::VecDeque;
use std::sync::Arc;

use orbit_core::layout::{place, shelf_title, Grip, TITLE_H};
use orbit_core::theme::{parse_hex, NamedTheme};
use orbit_core::{lerp, smooth, Camera, Config, Target, Theme, R, V2};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_LONGDATE, ENUM_DATE_FORMATS_FLAGS, TIME_NOSECONDS};

use super::a;
use super::assets::Assets;
use super::cards::{Crumb, Hit, Painter};
use super::hud::Action;
use super::menu::Menu;
use super::palette::{self, Palette};
use super::world::{Sources, Thing, World, HUB};
use crate::data::loader::{ImgSrc, Job, Loader, Msg};
use crate::data::telemetry::Telemetry;
use crate::sys::from_wide;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::sys::shell::unix;
use crate::sys::windows::{ThumbReq, Win};

pub struct Map {
    pub cfg: Config,
    pub themes: Vec<NamedTheme>,
    theme: Theme,
    theme_from: Theme,
    theme_t: f64,
    pub cam: Camera,
    pub world: World,
    pub src: Sources,
    pub assets: Assets,
    pub tele: Arc<Telemetry>,
    pub palette: Palette,
    pub menu: Menu,
    pub hover: Option<Thing>,
    /// Window highlighted by the Alt+Tab switcher.
    pub selected: Option<isize>,
    /// Letting go of Alt now leaves the map open instead of switching.
    pub staying: bool,
    /// Where the last step to a neighbour went, so that quick steps add up.
    stepped: Option<(Spot, (V2, f64))>,
    /// Where the cursor was when it last moved, and the spot on the map it pointed at.
    aim: Option<(V2, V2)>,
    /// The block the user is moving or resizing.
    hold: Option<Hold>,
    pub hits: Vec<Hit>,
    pub hud_hits: Vec<Hit>,
    pub crumbs: Vec<Crumb>,
    toast: Option<(String, f64)>,
    pub vp: R,
    pub s: f64,
    pub now: f64,
    pub clock: (String, String),
    pub fake_thumbs: bool,
    /// (avg ms, max ms, fps) when the frame counter is on.
    pub stats: Option<(f64, f64, f64)>,
    pub frame_ms: VecDeque<f64>,
}

const TOAST: f64 = 3.2;

/// A block in the user's hand.
struct Hold {
    id: Arc<str>,
    /// Its place when it was taken.
    from: R,
    grip: Grip,
    /// Where the cursor took it, in world units.
    at: V2,
    /// Lines it currently snaps to, in world units.
    lines: [Option<f64>; 2],
}

/// Something with neighbours: a cluster, a shelf in it, or an item in it, by position.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    Cluster(usize),
    Shelf(usize, usize),
    Item(usize, usize),
}

impl Map {
    pub fn new(cfg: Config, themes: Vec<NamedTheme>, loader: Loader, w: u32, h: u32, s: f64) -> Self {
        let vp = R::new(0.0, 0.0, w as f64, h as f64);
        let mut m = Self {
            theme: themes[0].theme,
            theme_from: themes[0].theme,
            theme_t: 1.0,
            cam: Camera::new(V2 { x: vp.w, y: vp.h }),
            world: World::new(vp.w / vp.h),
            src: Sources::default(),
            assets: Assets::new(loader),
            tele: Arc::default(),
            palette: Palette::default(),
            menu: Menu::default(),
            hover: None,
            selected: None,
            staying: false,
            stepped: None,
            aim: None,
            hits: vec![],
            hud_hits: vec![],
            hold: None,
            crumbs: vec![],
            toast: None,
            vp,
            s,
            now: 0.0,
            clock: Default::default(),
            fake_thumbs: false,
            stats: None,
            frame_ms: VecDeque::new(),
            cfg,
            themes,
        };
        m.rescan();
        m.apply_theme();
        m.theme_t = 1.0;
        m.resync();
        m.cam.fly_home();
        while m.cam.step(0.1) {}
        m.tick_clock();
        m
    }

    pub fn resize(&mut self, w: u32, h: u32, s: f64) {
        self.vp = R::new(0.0, 0.0, w as f64, h as f64);
        self.s = s;
        self.cam.vp = V2 { x: self.vp.w, y: self.vp.h };
        self.world.set_aspect(self.vp.w / self.vp.h);
        self.resync();
    }

    pub fn rescan(&self) {
        self.refresh_recents();
        self.assets.loader.request(Job::Games);
        self.assets.loader.request(Job::Apps);
    }

    pub fn refresh_recents(&self) {
        let folder = |p: &orbit_core::Pin| match &p.target {
            Target::Folder { path } => Some(path.as_str().into()),
            _ => None,
        };
        self.assets.loader.request(Job::Recents(self.cfg.pins.iter().filter_map(folder).collect()));
    }

    /// The block at this point and what dragging there does to it. `None` close up, where
    /// dragging always pans.
    fn block_at(&self, p: V2) -> Option<(Arc<str>, Option<Grip>)> {
        let small = |r: &R| r.w < self.vp.w * 0.95 && r.h < self.vp.h * 0.9;
        if self.palette.open {
            return None;
        }
        let out = 5.0 * self.s;
        for c in self.world.clusters.iter().rev() {
            let r = self.cam.to_screen(c.place.get());
            if !r.inset(-out).contains(p) {
                continue;
            }
            // Edges are easier to hit near a corner, where both directions apply.
            let side = |a: f64, b: f64, v: f64, d: f64| if v < a + d { -1 } else { (v > b - d) as i8 };
            let edge = |d: f64| (side(r.x, r.right(), p.x, d), side(r.y, r.bottom(), p.y, d));
            let mut grip = edge(7.0 * self.s);
            if grip != (0, 0) {
                let wide = edge(20.0 * self.s);
                grip = (if grip.0 != 0 { grip.0 } else { wide.0 }, if grip.1 != 0 { grip.1 } else { wide.1 });
            }
            let grip = match grip {
                (0, 0) if p.y < r.y + TITLE_H * self.cam.zoom() => Some(Grip::Move),
                (0, 0) => None,
                (x, y) => Some(Grip::Edge(x, y)),
            };
            return small(&r).then(|| (c.id.clone(), grip));
        }
        let r = self.cam.to_screen(self.world.hub.get());
        let d = p.dist(r.center());
        if !small(&r) || d > r.w / 2.0 + out {
            return None;
        }
        // Round, so its rim resizes it in every direction.
        let grip = if d > r.w / 2.0 - 9.0 * self.s { Grip::Edge(1, 1) } else { Grip::Move };
        Some((HUB.into(), Some(grip)))
    }

    /// What dragging at this point would do, for the mouse pointer.
    pub fn grip(&self, p: V2) -> Option<Grip> {
        match &self.hold {
            Some(h) => Some(h.grip),
            None if self.over_hud(p) => None,
            None => self.block_at(p)?.1,
        }
    }

    /// Id of the block at this point, if it is seen as a whole.
    pub fn block(&self, p: V2) -> Option<Arc<str>> {
        self.block_at(p).map(|b| b.0)
    }

    /// Takes the block at this point, if there is one to take.
    pub fn take(&mut self, p: V2) -> bool {
        let Some((id, Some(grip))) = self.block_at(p) else { return false };
        let Some(from) = self.block_rect(&id) else { return false };
        self.hold = Some(Hold { id, from, grip, at: self.cam.point_to_world(p), lines: [None; 2] });
        true
    }

    fn block_rect(&self, id: &str) -> Option<R> {
        self.world.blocks().find(|b| b.0 == id).map(|b| b.1)
    }

    pub fn holding(&self) -> bool {
        self.hold.is_some()
    }

    /// Moves the held block, or its edge, to where the cursor has gone since it was taken.
    pub fn carry(&mut self, by: V2, snap: bool) {
        let Some(h) = &mut self.hold else { return };
        let z = self.cam.zoom();
        let (dx, dy) = (by.x / z, by.y / z);
        let f = h.from;
        let others: Vec<R> = self.world.blocks().filter(|b| b.0 != &*h.id).map(|b| b.1).collect();
        let reach = snap.then_some(12.0 * self.s / z);
        let (to, lines) = match h.grip {
            Grip::Edge(..) if &*h.id == HUB => {
                let d = 2.0 * f.center().dist(V2 { x: h.at.x + dx, y: h.at.y + dy });
                let d = d.clamp(150.0, self.world.bounds.h * 0.8);
                (place(R::centered(f.center(), d, d), Grip::Move, &[], self.world.bounds, None).0, [None; 2])
            }
            Grip::Move => place(R::new(f.x + dx, f.y + dy, f.w, f.h), h.grip, &others, self.world.bounds, reach),
            Grip::Edge(ex, ey) => {
                let pull = |e: i8, at: f64, len: f64, d: f64| match e {
                    0 => (at, len),
                    1.. => (at, len + d),
                    _ => (at + d, len - d),
                };
                let (x, y) = (pull(ex, f.x, f.w, dx), pull(ey, f.y, f.h, dy));
                place(R::new(x.0, y.0, x.1, y.1), h.grip, &others, self.world.bounds, reach)
            }
        };
        h.lines = lines;
        let (id, resized) = (h.id.clone(), h.grip != Grip::Move);
        self.world.held = Some((id.clone(), to));
        if resized {
            self.resync();
        } else {
            self.world.carry(&id, to, snap);
        }
    }

    /// The config with a block made larger or smaller around its middle.
    pub fn scale_block(&self, id: &str, k: f64) -> Option<Config> {
        let r = self.block_rect(id)?;
        let (r, _) = place(R::centered(r.center(), r.w * k, r.h * k), Grip::Move, &[], self.world.bounds, None);
        let mut cfg = self.cfg.clone();
        cfg.place(id, r);
        Some(cfg)
    }

    /// Where on screen the thing is now that the resting cursor was put on. Gliding to a view
    /// moves the map under the cursor, and further scrolling should still go to the same thing.
    pub fn aimed(&mut self, p: V2) -> V2 {
        let world = match self.aim {
            Some((at, world)) if at.dist(p) < 3.0 => world,
            _ => self.cam.point_to_world(p),
        };
        let now = self.cam.to_screen(R::new(world.x, world.y, 0.0, 0.0));
        let now = V2 { x: now.x, y: now.y };
        // Panned out of sight: start over.
        let seen = self.vp.contains(now);
        self.aim = Some((p, if seen { world } else { self.cam.point_to_world(p) }));
        if seen { now } else { p }
    }

    /// Every view at this point, from home to the innermost card, as camera positions.
    fn views(&self, p: V2) -> Vec<(V2, f64)> {
        let mut out = vec![self.cam.home()];
        for h in self.hits.iter().filter(|h| h.rect.contains(p)) {
            let Some(t) = &h.thing else { continue };
            let f = self.framing_of(t, self.cam.to_world(h.rect));
            if f.1 > out[out.len() - 1].1 + 0.12 {
                out.push(f);
            }
        }
        out
    }

    /// Goes one view in or out. False if there is none.
    pub fn step_view(&mut self, p: V2, inward: bool) -> bool {
        let here = self.cam.destination().1;
        let v = self.views(p);
        let to = if inward { v.iter().find(|f| f.1 > here + 0.1) } else { v.iter().rfind(|f| f.1 < here - 0.1) };
        match to {
            Some(&f) => self.cam.fly(f),
            None => return false,
        }
        true
    }

    /// Glides to the nearest view, preferring those in the direction of travel.
    pub fn settle_view(&mut self, p: V2, inward: bool) {
        let here = self.cam.lz;
        let far = |f: &(V2, f64)| (f.1 - here).abs() + if (f.1 < here) == inward { 0.35 } else { 0.0 };
        if let Some(f) = self.views(p).into_iter().min_by(|a, b| far(a).total_cmp(&far(b))) {
            self.cam.fly(f);
        }
    }

    /// Lets go. Returns the config with the block's new place, or puts it back.
    pub fn drop_block(&mut self, keep: bool) -> Option<Config> {
        self.hold = None;
        let (id, r) = self.world.held.take()?;
        if !keep {
            self.resync();
            return None;
        }
        let mut cfg = self.cfg.clone();
        cfg.place(&id, r);
        Some(cfg)
    }

    /// Call after any change to the config or the data sources.
    pub fn resync(&mut self) {
        self.cam.feel = self.cfg.motion.feel(self.cfg.motion_speed);
        self.world.pace = self.cam.feel.cards;
        self.world.sync(&self.cfg, &self.src, unix(std::time::SystemTime::now()));
        self.cam.set_world(self.world.bounds);
        if self.palette.open {
            self.search();
        }
    }

    pub fn apply_theme(&mut self) {
        let t = self.themes.iter().find(|t| t.id == self.cfg.theme).unwrap_or(&self.themes[0]);
        let mut next = t.theme;
        if let Some(c) = self.cfg.accent.as_deref().and_then(parse_hex) {
            next.accent = c;
        }
        self.theme_from = self.theme_now();
        self.theme = next;
        self.theme_t = 0.0;
    }

    pub fn theme_now(&self) -> Theme {
        if self.theme_t >= 1.0 {
            return self.theme;
        }
        self.theme_from.lerp(&self.theme, smooth(0.0, 1.0, self.theme_t) as f32)
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), self.now));
    }

    /// Changes whenever the HUD would look different; `None` while it is animating.
    pub fn hud_state(&self) -> Option<u64> {
        if self.theme_t < 1.0 || self.menu.visible() || self.palette.open || self.palette.show.x > 0.01 || self.toast.is_some() || self.stats.is_some() {
            return None;
        }
        let mut h = std::hash::DefaultHasher::new();
        for c in &self.crumbs {
            c.title.hash(&mut h);
        }
        let title = self.selected.and_then(|s| self.world.windows().find(|w| w.1.hwnd == s)).map(|w| &w.1.title);
        (self.selected, self.staying, title, self.cfg.view.label(), self.vp.w as u32, self.vp.h as u32).hash(&mut h);
        Some(h.finish())
    }

    pub fn toast_now(&self) -> Option<(String, f64)> {
        let (t, at) = self.toast.as_ref()?;
        let age = self.now - at;
        Some((t.clone(), smooth(0.0, 0.15, age) * (1.0 - smooth(TOAST - 0.4, TOAST, age))))
    }

    pub fn search(&mut self) {
        let names: Vec<(String, String)> = self.themes.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
        self.palette.update(&self.world, &self.src.apps, &names);
        let q = self.palette.text.trim().to_lowercase();
        self.world.light(|s| q.is_empty() || palette::matches(&q, s).is_some());
    }

    pub fn set_windows(&mut self, w: Vec<Win>) -> bool {
        if self.src.windows == w {
            return false;
        }
        self.src.windows = w;
        self.resync();
        true
    }

    /// Returns true when the message changed something visible, or the message back when it
    /// is for the host.
    pub fn accept(&mut self, m: Msg) -> Result<bool, Msg> {
        match self.assets.accept(m) {
            None => return Ok(true),
            Some(Msg::Apps(v)) => self.src.apps = v,
            Some(Msg::Games(v)) => self.src.library = v,
            Some(Msg::Recents(v)) => self.src.recents = v,
            Some(Msg::Telemetry(t)) => {
                self.tele = t;
                self.tick_clock();
                return Ok(true);
            }
            Some(other) => return Err(other),
        }
        self.resync();
        Ok(true)
    }

    /// Local time and date in the user's own format.
    pub fn tick_clock(&mut self) {
        let mut buf = [0u16; 80];
        unsafe {
            GetTimeFormatEx(None, TIME_NOSECONDS, None, None, Some(&mut buf));
            self.clock.0 = from_wide(&buf);
            buf = [0; 80];
            GetDateFormatEx(None, ENUM_DATE_FORMATS_FLAGS(DATE_LONGDATE.0), None, None, Some(&mut buf), None);
            self.clock.1 = from_wide(&buf);
        }
    }

    /// Advances every animation. Returns true while anything still moves.
    pub fn step(&mut self, dt: f64) -> bool {
        self.now += dt;
        self.assets.now = self.now;
        let mut moving = self.cam.step(dt);
        moving |= self.world.step(dt);
        moving |= self.palette.show.settle(self.palette.open as u8 as f64, 26.0, dt, 0.004);
        moving |= self.step_menu(dt);
        if self.theme_t < 1.0 {
            self.theme_t += dt / 0.35;
            moving = true;
        }
        if let Some((_, at)) = self.toast {
            let age = self.now - at;
            if age > TOAST {
                self.toast = None;
            }
            moving |= !(0.2..TOAST - 0.45).contains(&age);
        }
        moving | self.assets.busy
    }

    /// Seconds until something changes by itself although nothing is moving.
    pub fn next_change(&self) -> Option<f64> {
        self.toast.as_ref().map(|(_, at)| (TOAST - 0.44 - (self.now - at)).max(0.0))
    }

    pub fn draw(&mut self, g: &mut Gfx, thumbs: &mut Vec<ThumbReq>) {
        self.assets.upload(g);
        self.hits.clear();
        self.crumbs.clear();
        let t = self.theme_now();
        let z = self.cam.zoom();
        let rel = self.cam.lz - self.cam.home_lz();
        let paper = self.cfg.wallpaper.as_deref().map(|p| ImgSrc::File(p.into()));
        let papered = paper.is_some_and(|src| {
            let Some((img, fade)) = self.assets.image(&src, self.vp.w.max(self.vp.h)) else { return false };
            // Drifts a little closer while zooming in, and steps back so contents stay readable.
            let near = smooth(0.0, 3.0, rel);
            g.draw_image(img, &self.vp.scaled(1.0 + 0.08 * near), 0.0, fade);
            let dim = self.cfg.wallpaper_dim;
            g.fill(&self.vp, 0.0, a(t.bg, lerp(dim, dim.max(0.8), near)));
            true
        });
        self.backdrop(g, &t, rel, !papered);

        let dim = lerp(1.0, 0.35, self.palette.show.x * (!self.palette.text.trim().is_empty()) as u8 as f64);
        let mut p = Painter {
            g,
            assets: &mut self.assets,
            t,
            cam: &self.cam,
            vp: self.vp,
            s: self.s,
            unix: unix(std::time::SystemTime::now()),
            tele: &self.tele,
            hover: self.hover.as_ref(),
            selected: self.selected,
            hits: &mut self.hits,
            crumbs: &mut self.crumbs,
            thumbs,
            fake_thumbs: self.fake_thumbs,
            alpha: dim,
        };
        p.hub(self.cam.to_screen(self.world.hub.get()), &self.clock);
        let held = self.hold.as_ref().map(|h| &*h.id);
        let is_held = |c: &&super::world::Cluster| held == Some(&*c.id);
        let list = &self.world.clusters;
        // The one in the user's hand goes on top.
        for c in list.iter().filter(|c| !is_held(c)).chain(list.iter().filter(is_held)) {
            let sr = self.cam.to_screen(c.place.get());
            if !sr.intersects(&self.vp) {
                continue;
            }
            p.alpha = 1.0;
            let th = Thing::Cluster(c.id.clone());
            p.hits.push(Hit { rect: sr, act: Action::Primary(th.clone()), thing: Some(th) });
            p.crumb(&c.title, &sr);
            let radius = (12.0 * z).min(26.0 * self.s);
            p.g.fill(&sr, radius, a(t.card, if papered { 0.66 } else { 0.42 }));
            let near = p.hover == Some(&Thing::Cluster(c.id.clone()));
            if is_held(&c) {
                p.g.fill(&sr, radius, a(t.card, 0.92));
                p.g.stroke(&sr, radius, 2.0 * self.s, a(t.accent, 0.95));
            } else {
                p.g.stroke(&sr, radius, self.s, a(t.border, if near { 0.9 } else { 0.45 }));
            }
            if near && sr.h < self.vp.h * 0.9 {
                // Resize handle.
                let (x, y, s) = (sr.right(), sr.bottom(), self.s);
                for d in [9.0, 14.0, 19.0] {
                    let (from, to) = (V2 { x: x - d * s, y: y - 5.0 * s }, V2 { x: x - 5.0 * s, y: y - d * s });
                    p.g.line(from, to, 1.6 * s, a(t.text2, 0.9));
                }
            }
            if c.is_dock() {
                for i in &c.items {
                    p.alpha = i.show.x.clamp(0.0, 1.0) * lerp(0.14, 1.0, i.lit.x.clamp(0.0, 1.0));
                    p.card(self.cam.to_screen(i.place.get()), &i.spec);
                }
                continue;
            }
            let px = (TITLE_H * z * 0.44).min(24.0 * self.s);
            let (x, y) = (sr.x + 14.0 * z, sr.y + TITLE_H * z * 0.62 - px * 0.68);
            let w = p.g.text(&c.title, Font::Bold, px, x, y, sr.w * 0.5, Align::Left, t.text);
            let room = sr.w - w - 44.0 * z;
            p.g.text(&c.note, Font::Body, px * 0.88, sr.right() - 14.0 * z, y + px * 0.1, room, Align::Right, t.muted);
            if c.items.is_empty() {
                let px = px * 0.95;
                let hint = if &*c.id == "windows" { "Windows you open appear here" } else { "Right-click anything to pin it, or drop files here" };
                p.g.text(hint, Font::Body, px, sr.center().x, sr.center().y, sr.w * 0.9, Align::Center, t.muted);
            }
            for s in &c.shelves {
                let r = self.cam.to_screen(s.place.get());
                if !r.intersects(&self.vp) {
                    continue;
                }
                let th = Thing::Shelf(s.id.clone());
                let on = p.hover == Some(&th);
                p.hits.push(Hit { rect: r, act: Action::Primary(th.clone()), thing: Some(th) });
                p.crumb(&s.title, &r);
                let radius = (8.0 * z).min(18.0 * self.s);
                p.g.fill(&r, radius, a(t.bg, 0.38));
                p.g.stroke(&r, radius, self.s, a(if on { t.accent } else { t.border }, if on { 0.9 } else { 0.35 }));
                let th = shelf_title(r, z);
                let px = (th * 0.5).min(26.0 * self.s);
                let (x, y) = (r.x + th * 0.35, r.y + th * 0.5 - px * 0.68);
                let w = p.g.text(&s.title, Font::Bold, px, x, y, r.w * 0.75, Align::Left, t.text);
                let count = s.count.to_string();
                p.g.text(&count, Font::Body, px * 0.86, r.right() - th * 0.35, y + px * 0.1, r.w - w - th, Align::Right, t.muted);
            }
            for i in &c.items {
                let show = i.show.x.clamp(0.0, 1.0);
                p.alpha = show * lerp(0.14, 1.0, i.lit.x.clamp(0.0, 1.0));
                p.card(self.cam.to_screen(i.place.get()).scaled(lerp(0.86, 1.0, show)), &i.spec);
            }
        }
        for (n, line) in self.hold.iter().flat_map(|h| h.lines).enumerate() {
            let Some(v) = line else { continue };
            let at = self.cam.to_screen(R::new(v, v, 0.0, 0.0));
            let (from, to) = if n == 0 {
                (V2 { x: at.x, y: 0.0 }, V2 { x: at.x, y: self.vp.h })
            } else {
                (V2 { x: 0.0, y: at.y }, V2 { x: self.vp.w, y: at.y })
            };
            g.line(from, to, 1.2 * self.s, a(t.accent, 0.7));
        }
    }

    /// Orbit rings and a parallax star field; both fade as the camera gets close.
    fn backdrop(&self, g: &mut Gfx, t: &Theme, rel: f64, stars: bool) {
        let far = 1.0 - smooth(0.4, 2.2, rel);
        if far <= 0.01 {
            return;
        }
        let c = self.cam.c;
        for i in 0..if stars { 110u32 } else { 0 } {
            let h = |k: u32| (i.wrapping_mul(k) >> 8) as f64 / (1u32 << 24) as f64;
            let depth = 0.12 + 0.3 * h(0x9E37_79B1);
            let k = (rel * depth).exp();
            let wrap = |f: f64, c: f64, span: f64| ((f - 0.5) * span * k - c * depth * k).rem_euclid(span);
            let x = wrap(h(0x85EB_CA6B), c.x, self.vp.w);
            let y = wrap(h(0xC2B2_AE35), c.y, self.vp.h);
            let d = (1.0 + 1.2 * h(0x27D4_EB2F)) * self.s;
            g.fill(&R::new(x, y, d, d), 0.0, a(t.muted, (0.25 + depth) * far));
        }
        let hub = self.cam.to_screen(self.world.hub.get());
        for (i, k) in [1.45, 2.15, 3.0].into_iter().enumerate() {
            let r = hub.w / 2.0 * k;
            g.orbit(hub.center(), r * 1.25, r, self.s, a(t.ring, far * (0.9 - 0.2 * i as f64)), &self.vp);
        }
    }

    /// Topmost hit under a point; HUD first.
    pub fn hit(&self, p: V2) -> Option<&Hit> {
        let find = |v: &'_ [Hit]| v.iter().rposition(|h| h.rect.contains(p));
        find(&self.hud_hits).map(|i| &self.hud_hits[i]).or_else(|| find(&self.hits).map(|i| &self.hits[i]))
    }

    pub fn over_hud(&self, p: V2) -> bool {
        self.hud_hits.iter().any(|h| h.rect.contains(p))
    }

    /// Lets the wheel go as deep as whatever is under the cursor still has something to show.
    pub fn limit_zoom(&mut self, p: V2) {
        let hit = self.hits.iter().rev().find(|h| h.rect.contains(p) && h.thing.is_some());
        let Some((r, thing)) = hit.and_then(|h| Some((h.rect, h.thing.as_ref()?))) else {
            self.cam.max_lz = self.cam.home_lz() + 2.5;
            return;
        };
        let fill = if matches!(thing, Thing::Folder(_)) { 1.6 } else { 1.05 };
        self.cam.max_lz = self.cam.framing(self.cam.to_world(r), fill).1.max(self.cam.home_lz() + 0.5);
    }

    /// Flies to a thing already on screen (at any depth) or known to the world.
    pub fn fly_to(&mut self, t: &Thing) -> bool {
        let on_screen = self.hits.iter().rev().find(|h| h.thing.as_ref() == Some(t)).map(|h| self.cam.to_world(h.rect));
        let Some(r) = self.world.rect_of(t).or(on_screen) else { return false };
        self.fly_to_rect(t, r);
        true
    }

    /// Flies to one particular appearance of a thing, given in world units.
    pub fn fly_to_rect(&mut self, t: &Thing, r: R) {
        self.cam.fly(self.framing_of(t, r));
    }

    pub fn framing_of(&self, t: &Thing, r: R) -> (V2, f64) {
        let fill = if matches!(t, Thing::Cluster(_) | Thing::Shelf(_)) { 0.93 } else { 0.86 };
        self.cam.framing(r, fill)
    }

    fn spot(&self, s: Spot) -> Option<(Thing, R)> {
        let c = |i: usize| self.world.clusters.get(i);
        match s {
            Spot::Cluster(i) => c(i).map(|c| (Thing::Cluster(c.id.clone()), c.goal)),
            Spot::Shelf(i, k) => c(i)?.shelves.get(k).map(|s| (Thing::Shelf(s.id.clone()), s.goal)),
            Spot::Item(i, k) => c(i)?.items.get(k).map(|x| (x.spec.thing.clone(), x.goal)),
        }
    }

    /// The deepest thing that currently fills most of the view.
    fn here(&self) -> Option<Spot> {
        let mid = self.vp.center();
        let fills = |r: R| {
            let s = self.cam.to_screen(r);
            s.contains(mid) && (s.w > self.vp.w * 0.5 || s.h > self.vp.h * 0.6)
        };
        let i = self.world.clusters.iter().position(|c| fills(c.goal))?;
        let c = &self.world.clusters[i];
        let item = c.items.iter().position(|x| fills(x.goal)).map(|k| Spot::Item(i, k));
        let shelf = || c.shelves.iter().position(|s| fills(s.goal)).map(|k| Spot::Shelf(i, k));
        Some(item.or_else(shelf).unwrap_or(Spot::Cluster(i)))
    }

    /// Moves to the next or previous thing at the current depth: game to game, shelf to shelf,
    /// cluster to cluster.
    pub fn neighbour(&mut self, d: isize) {
        let last = self.stepped.filter(|s| s.1 == self.cam.destination()).map(|s| s.0);
        let here = last.or_else(|| self.here());
        let turn = |k: usize, n: usize| (k as isize + d).rem_euclid(n.max(1) as isize) as usize;
        let clusters = &self.world.clusters;
        let to = match here {
            None => Spot::Cluster(0),
            Some(Spot::Cluster(i)) => Spot::Cluster(turn(i, clusters.len())),
            Some(Spot::Shelf(i, k)) => Spot::Shelf(i, turn(k, clusters.get(i).map_or(0, |c| c.shelves.len()))),
            Some(Spot::Item(i, k)) => {
                let Some(items) = clusters.get(i).map(|c| &c.items) else { return };
                let shelf = items.get(k).and_then(|x| x.spec.shelf.clone());
                let same: Vec<usize> = (0..items.len()).filter(|&j| items[j].spec.shelf == shelf).collect();
                let at = same.iter().position(|&j| j == k).unwrap_or(0);
                Spot::Item(i, same.get(turn(at, same.len())).copied().unwrap_or(k))
            }
        };
        let Some((t, r)) = self.spot(to) else { return };
        self.fly_to_rect(&t, r);
        self.stepped = Some((to, self.cam.destination()));
    }

    /// Zooms out one level. False when already at the top.
    pub fn up(&mut self) -> bool {
        if self.cam.lz < self.cam.home_lz() + 0.05 {
            return false;
        }
        // The innermost crumb is where we are; its parent is where we go.
        let here = self.cam.lz;
        let parent = self
            .crumbs
            .iter()
            .rev()
            .map(|c| self.cam.framing(c.world, 0.9))
            .find(|f| f.1 < here - 0.12);
        match parent {
            Some(f) => self.cam.fly(f),
            None => self.cam.fly_home(),
        }
        true
    }
}
