use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::geom::R;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Stellar,
    Matrix,
    Spectra,
}

impl View {
    pub const ALL: [View; 3] = [View::Stellar, View::Matrix, View::Spectra];
    pub fn label(self) -> &'static str {
        match self {
            View::Stellar => "Stellar",
            View::Matrix => "Matrix",
            View::Spectra => "Spectra",
        }
    }
}

/// What a pin opens.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Target {
    /// Zoomable directory.
    Folder { path: String },
    /// Anything ShellExecute understands: exe, document, URL, `shell:` path.
    Open {
        command: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        args: Vec<String>,
    },
    /// PowerToys Command Palette (Win+Alt+Space).
    PowerToys,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub title: String,
    pub target: Target,
    /// Cluster id; None is the default "pinned" cluster.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// How everything on the map moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// Slow and flat: little zooming out on the way.
    Calm,
    #[default]
    Smooth,
    Snappy,
    /// Nothing travels; views change at once.
    Off,
}

/// Motion settings in the units the animations use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feel {
    /// Flight speed factor. Infinite when motion is off.
    pub flight: f64,
    /// How far flights back out while travelling (van Wijk's rho).
    pub swoop: f64,
    /// Spring stiffness of wheel zoom.
    pub zoom: f64,
    /// Spring stiffness of cards moving into place.
    pub cards: f64,
}

impl Motion {
    pub const ALL: [Motion; 4] = [Motion::Calm, Motion::Smooth, Motion::Snappy, Motion::Off];
    pub fn label(self) -> &'static str {
        match self {
            Motion::Calm => "Calm",
            Motion::Smooth => "Smooth",
            Motion::Snappy => "Snappy",
            Motion::Off => "Off",
        }
    }
    pub fn feel(self, speed: f64) -> Feel {
        let k = speed.clamp(MIN_TUNE, MAX_TUNE);
        let f = |flight, swoop, zoom: f64, cards: f64| Feel { flight: flight * k, swoop, zoom: zoom * k, cards: cards * k };
        match self {
            Motion::Calm => f(0.7, 0.95, 11.0, 9.0),
            Motion::Smooth => f(1.0, 1.35, 17.0, 13.0),
            Motion::Snappy => f(1.7, 1.35, 28.0, 22.0),
            Motion::Off => Feel { flight: f64::INFINITY, swoop: 1.35, zoom: 1e4, cards: 1e4 },
        }
    }
}

/// Limits for the speed and wheel multipliers.
pub const MIN_TUNE: f64 = 0.4;
pub const MAX_TUNE: f64 = 2.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WheelMode {
    #[default]
    Free,
    /// Zooms freely, then glides to the nearest view: home, a block, a shelf or a card.
    Settle,
    /// Every notch goes one view further in or out.
    Step,
}

impl WheelMode {
    pub const ALL: [WheelMode; 3] = [WheelMode::Free, WheelMode::Settle, WheelMode::Step];
    pub fn label(self) -> &'static str {
        match self {
            WheelMode::Free => "Free",
            WheelMode::Settle => "Settle on the nearest view",
            WheelMode::Step => "One view per notch",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AltTabStyle {
    /// The windows fade in where they are and fade out again. Nothing travels.
    #[default]
    Fade,
    /// Pull back from the current app and dive into the chosen one.
    Fly,
    Instant,
}

impl AltTabStyle {
    pub const ALL: [AltTabStyle; 3] = [AltTabStyle::Fade, AltTabStyle::Fly, AltTabStyle::Instant];
    pub fn label(self) -> &'static str {
        match self {
            AltTabStyle::Fade => "Fade",
            AltTabStyle::Fly => "Fly",
            AltTabStyle::Instant => "Instant",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn label(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

/// An app that always has a place beside home, showing its window live.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dock {
    pub side: Side,
    pub title: String,
    /// Starts it when it is not running: an exe path or `shell:AppsFolder\\<id>`.
    pub command: String,
}

/// More would leave no room for anything else on that side.
pub const MAX_DOCKS: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: String,
    /// Overrides the theme's primary accent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    pub view: View,
    /// Replace the system Alt+Tab with the map.
    pub alt_tab: bool,
    pub alt_tab_style: AltTabStyle,
    /// Holding Alt until the map has settled, without picking a window, keeps the map open.
    pub hold_to_stay: bool,
    pub motion: Motion,
    /// Fine tuning on top of the motion preset.
    pub motion_speed: f64,
    /// Zoom per wheel notch, 1 = default.
    pub wheel_zoom: f64,
    pub wheel_mode: WheelMode,
    /// Image behind the map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    /// How much of the wallpaper the theme colour covers, 0 to 1.
    pub wallpaper_dim: f64,
    /// The elevated key listener is installed, see `sys/keys.rs`.
    pub admin_windows: bool,
    pub groups: Vec<String>,
    /// Blocks the user has moved, by layout and block id: x, y, width, height in world units.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub placed: BTreeMap<String, BTreeMap<String, [f64; 4]>>,
    pub docks: Vec<Dock>,
    pub pins: Vec<Pin>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "helios".into(),
            accent: None,
            view: View::Stellar,
            alt_tab: true,
            alt_tab_style: AltTabStyle::default(),
            hold_to_stay: true,
            motion: Motion::default(),
            motion_speed: 1.0,
            wheel_zoom: 1.0,
            wheel_mode: WheelMode::Free,
            wallpaper: None,
            wallpaper_dim: 0.5,
            admin_windows: false,
            groups: vec![],
            placed: BTreeMap::new(),
            docks: vec![],
            pins: vec![],
        }
    }
}

impl Config {
    /// Where the user put a block in the current layout.
    pub fn place_of(&self, id: &str) -> Option<R> {
        let [x, y, w, h] = *self.placed.get(self.view.label())?.get(id)?;
        ([x, y, w, h].iter().all(|v| v.is_finite()) && w > 0.0 && h > 0.0).then(|| R::new(x, y, w, h))
    }

    /// Forgets where the user put a block. False if it was never moved.
    pub fn unplace(&mut self, id: &str) -> bool {
        self.placed.get_mut(self.view.label()).is_some_and(|m| m.remove(id).is_some())
    }

    pub fn place(&mut self, id: &str, r: R) {
        let at = [r.x, r.y, r.w, r.h].map(|v| (v * 10.0).round() / 10.0);
        self.placed.entry(self.view.label().into()).or_default().insert(id.into(), at);
    }

    pub fn with_default_pins(home: &str) -> Self {
        let folder = |n: &str| Pin {
            title: n.into(),
            target: Target::Folder { path: format!(r"{home}\{n}") },
            group: None,
        };
        Self { pins: vec![folder("Documents"), folder("Downloads"), folder("Pictures")], ..Self::default() }
    }

    pub fn parse(src: &str) -> Result<Self, String> {
        toml::from_str(src).map_err(|e| e.to_string())
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("config is always representable as TOML")
    }

    /// Reads a v0.1 `workspace.toml`. Widgets and Steam games are dropped because v0.2
    /// discovers them itself; everything the user pinned is kept.
    pub fn from_v1(src: &str) -> Option<Self> {
        let v: toml::Value = toml::from_str(src).ok()?;
        let mut cfg = Self::default();
        if let Some(t) = v.get("theme_id").and_then(|t| t.as_str()) {
            cfg.theme = t.into();
        }
        if let Some(m) = v.get("view_mode").cloned().and_then(|m| m.try_into().ok()) {
            cfg.view = m;
        }
        for n in v.get("nodes")?.as_array()? {
            let (Some(title), Some(t)) = (n.get("title").and_then(|t| t.as_str()), n.get("target")) else {
                continue;
            };
            let s = |k: &str| t.get(k).and_then(|x| x.as_str()).map(str::to_string);
            let args = || {
                let a = t.get("args").and_then(|a| a.as_array());
                a.map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
            };
            let target = match t.get("type").and_then(|x| x.as_str()) {
                Some("folder") => s("path").map(|path| Target::Folder { path }),
                Some("app" | "game") => s("executable").map(|command| Target::Open { command, args: args() }),
                Some("url") => s("url").map(|command| Target::Open { command, args: vec![] }),
                Some("shortcut") if s("hotkey").is_some_and(|h| h.eq_ignore_ascii_case("win+alt+space")) => {
                    Some(Target::PowerToys)
                }
                Some("shortcut") => s("command").map(|command| Target::Open { command, args: vec![] }),
                _ => None,
            };
            if let Some(target) = target {
                cfg.pin(Pin { title: title.into(), target, group: None });
            }
        }
        Some(cfg)
    }

    /// Gives an app a place on one side. It has only one place, so this also moves it.
    pub fn dock(&mut self, dock: Dock) -> Result<(), String> {
        let others = |d: &&Dock| d.side == dock.side && d.command != dock.command;
        if self.docks.iter().filter(others).count() >= MAX_DOCKS {
            return Err(format!("The {} side already has {MAX_DOCKS} apps", dock.side.label()));
        }
        self.docks.retain(|d| d.command != dock.command);
        self.docks.push(dock);
        Ok(())
    }

    /// Adds a pin unless the same target is already pinned in that group.
    pub fn pin(&mut self, pin: Pin) -> bool {
        if self.pins.iter().any(|p| p.target == pin.target && p.group == pin.group) {
            return false;
        }
        self.pins.push(pin);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_v1_and_round_trips() {
        let v1 = r##"
theme_id = "minimal_nord"
view_mode = "matrix"
[[nodes]]
title = "Projects"
[nodes.target]
type = "folder"
path = 'H:\Projects'
[[nodes]]
title = "Projects again"
[nodes.target]
type = "folder"
path = 'H:\Projects'
[[nodes]]
title = "12:00"
[nodes.target]
type = "widget"
widget_kind = "clock"
[[nodes]]
title = "Term"
[nodes.target]
type = "app"
executable = "wt.exe"
args = ["-d", "."]
"##;
        let c = Config::from_v1(v1).unwrap();
        assert_eq!((c.theme.as_str(), c.view, c.pins.len()), ("minimal_nord", View::Matrix, 2));
        assert_eq!(Config::parse(&c.to_toml()).unwrap(), c);
    }

    #[test]
    fn older_configs_get_the_new_defaults() {
        let c = Config::parse("theme = \"helios\"\nalt_tab = false\ngroups = []").unwrap();
        assert_eq!(c, Config { alt_tab: false, ..Config::default() });
        assert!(c.hold_to_stay && c.motion_speed == 1.0);
    }

    #[test]
    fn blocks_keep_their_place_per_layout() {
        let mut c = Config::default();
        c.place("dock:left:zen.exe --new", R::new(1.0, -2.0, 300.04, 200.0));
        let mut c: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(c.place_of("dock:left:zen.exe --new"), Some(R::new(1.0, -2.0, 300.0, 200.0)));
        c.view = View::Matrix;
        assert_eq!(c.place_of("dock:left:zen.exe --new"), None);
    }

    #[test]
    fn docks_move_between_sides_and_have_a_limit() {
        let mut c = Config::default();
        let d = |side, n: &str| Dock { side, title: n.into(), command: n.into() };
        for n in ["a", "b", "c"] {
            c.dock(d(Side::Left, n)).unwrap();
        }
        assert!(c.dock(d(Side::Left, "d")).is_err());
        c.dock(d(Side::Right, "a")).unwrap();
        assert_eq!(c.docks.iter().filter(|x| x.command == "a").count(), 1);
        c.dock(d(Side::Left, "d")).unwrap();
        c.pin(Pin { title: "Zen".into(), target: Target::Open { command: r"shell:AppsFolder\X".into(), args: vec![] }, group: None });
        assert_eq!(Config::parse(&c.to_toml()).unwrap(), c);
    }

    #[test]
    fn faster_presets_are_faster() {
        let f = |m: Motion| m.feel(1.0).flight;
        assert!(f(Motion::Calm) < f(Motion::Smooth) && f(Motion::Smooth) < f(Motion::Snappy));
        assert!(Motion::Smooth.feel(99.0).flight <= MAX_TUNE);
    }
}
