//! Owns the world, camera and data, and turns them into frames.
mod blocks;
mod draw;
mod fingers;
mod focus;
mod neighbour;
mod reading;
mod state;
mod view;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use orbit_core::theme::NamedTheme;
use orbit_core::{Camera, Config, Input, Spring, Target, Theme, R, V2};

use self::blocks::Hold;
use self::neighbour::Spot;
use super::assets::Assets;
use super::card_drag::CardDrag;
use super::cards::{Crumb, Hit};
use super::menu::Menu;
use super::palette::Palette;
use super::photo_viewer::PhotoViewer;
use super::pulse::Pulse;
use super::tray_popup::TrayPopup;
use super::world::{Sources, Thing, World};
use crate::data::loader::{ImgSrc, Job, Loader};
use crate::data::telemetry::Telemetry;
use crate::sys::audio::Sound;
use crate::sys::settings::animations_on;
use crate::sys::touch::has_screen;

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
    pub insights: Vec<(String, bool)>,
    pub(super) wallpaper_src: Option<ImgSrc>,
    /// The music, and the colours to show it in.
    pub pulse: Pulse,
    pub palette: Palette,
    pub menu: Menu,
    pub hover: Option<Thing>,
    /// Which appearance of the highlighted thing is meant, by its middle in world units.
    picked: Option<(Thing, V2)>,
    /// Window highlighted by the Alt+Tab switcher.
    pub selected: Option<isize>,
    /// Letting go of Alt now leaves the map open instead of switching.
    pub staying: bool,
    /// Where the last step to a neighbour went, so that quick steps add up.
    stepped: Option<(Spot, (V2, f64))>,
    /// Where the cursor was when it last moved, and the spot on the map it pointed at.
    aim: Option<(V2, V2)>,
    /// The file whose scroll bar the user holds.
    pub bar: Option<Arc<str>>,
    /// The controls have the size for fingers, and how far they have grown.
    pub touch: bool,
    pub(super) finger: Spring,
    /// The window a finger carries, and where to.
    pub split: Option<(isize, V2)>,
    /// What fingers can do is shown.
    pub guide: bool,
    /// The block the user is moving or resizing.
    hold: Option<Hold>,
    /// A card being dragged onto Pinned or a pin group.
    pub card_drag: Option<CardDrag>,
    /// Touch long-press progress ring `(screen_pos, 0..1)` drawn on the HUD.
    pub touch_ring: Option<(V2, f64)>,
    /// Last pointer screen position for button hover highlights.
    pub pointer: V2,
    /// In-home photo viewer overlay state.
    pub photo: PhotoViewer,
    pub photo_dragging: bool,
    /// Native system-tray icons popup above the bottom-right chevron.
    pub tray_popup: TrayPopup,
    /// Currently focused Home widget id (receives keyboard input) and its transient input draft.
    pub widget_focus: Option<Arc<str>>,
    pub widget_draft: String,
    pub hits: Vec<Hit>,
    pub hud_hits: Vec<Hit>,
    pub crumbs: Vec<Crumb>,
    toast: Option<(String, f64)>,
    pub vp: R,
    pub s: f64,
    pub now: f64,
    pub clock: (String, String),
    pub fake_thumbs: bool,
    /// Animation effects are turned off in Windows.
    pub still: bool,
    /// The next list of apps counts even if it only has another order.
    pub reorder: bool,
    /// No taskbar is on the screen, so the map offers what it would open.
    pub barless: bool,
    /// The tray icons are not on the screen, but WinRust's bar can show them.
    pub tray: bool,
    /// The volume, once it is known.
    pub sound: Option<Sound>,
    /// The volume slider while it is held.
    pub slide: Option<R>,
    /// How far the buttons at the bottom right are unfolded.
    pub(super) unfold: Spring,
    /// Whether a minimised window still has a picture, once that is known.
    pub pictures: HashMap<isize, bool>,
    /// (avg ms, max ms, fps) when the frame counter is on.
    pub stats: Option<(f64, f64, f64)>,
    pub frame_ms: VecDeque<f64>,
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
            insights: vec![],
            wallpaper_src: None,
            pulse: Pulse::default(),
            palette: Palette::default(),
            menu: Menu::default(),
            hover: None,
            picked: None,
            selected: None,
            staying: false,
            stepped: None,
            aim: None,
            hits: vec![],
            hud_hits: vec![],
            bar: None,
            touch: cfg.input == Input::Touch,
            finger: Spring::at((cfg.input == Input::Touch) as u8 as f64),
            split: None,
            guide: false,
            hold: None,
            card_drag: None,
            touch_ring: None,
            pointer: V2::default(),
            photo: PhotoViewer::default(),
            photo_dragging: false,
            tray_popup: TrayPopup::default(),
            widget_focus: None,
            widget_draft: String::new(),
            crumbs: vec![],
            toast: None,
            vp,
            s,
            now: 0.0,
            clock: Default::default(),
            fake_thumbs: false,
            still: !animations_on(),
            reorder: true,
            barless: false,
            tray: false,
            sound: None,
            slide: None,
            unfold: Spring::at(cfg.buttons_open as u8 as f64),
            pictures: HashMap::new(),
            stats: None,
            frame_ms: VecDeque::new(),
            cfg,
            themes,
        };
        m.rescan();
        m.apply_theme();
        m.theme_t = 1.0;
        m.resync();
        m.cam.jump(m.cam.home());
        m.tick_clock();
        m
    }

    pub fn resize(&mut self, w: u32, h: u32, s: f64) {
        self.vp = R::new(0.0, 0.0, w as f64, h as f64);
        self.s = s;
        self.cam.vp = V2 { x: self.vp.w, y: self.vp.h };
        // A monitor on a desk can stand upright too, and keeps the layout it always had.
        self.world.set_shape(self.vp.w / self.vp.h, h > w && has_screen());
        self.resync();
    }

    pub fn rescan(&mut self) {
        self.reorder = true;
        self.look_for_new();
    }

    /// Finds apps and games that came or went, without reordering the rest.
    pub fn look_for_new(&self) {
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
}
