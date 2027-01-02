//! The config file: pins, docks and settings.

mod choices;
mod places;
mod v1;
mod visual;
mod widget;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use choices::{AltTabStyle, Feel, Input, Motion, View, WheelMode, MAX_TUNE, MIN_TUNE};
pub use visual::{Colours, Effect, Frames, Strength, Visual};
pub use widget::{TodoItem, Widget};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn label(self) -> &'static str {
        match self { Side::Left => "left", Side::Right => "right" }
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
    /// The Win key on its own opens the map instead of Start.
    pub win_key: bool,
    /// One more turn of the wheel on something that fills the view opens it.
    pub scroll_opens: bool,
    /// Open photos inside Home with swipe browsing instead of launching the default app.
    pub inline_photo_viewer: bool,
    /// Windows that take up little of the screen come and go without the camera flying.
    pub small_instant: bool,
    /// A game controller steers the map.
    pub controller: bool,
    /// Whether the controls have the size for fingers.
    pub input: Input,
    /// On touch screens: the bar at the bottom of other programs that leads home.
    pub home_handle: bool,
    /// A tap on something to type in brings up the keyboard on the screen, if there is no other.
    pub touch_keyboard: bool,
    /// The screen about gestures was shown.
    pub guide_seen: bool,
    /// What the buttons do has been explained once.
    pub controller_explained: bool,
    /// The buttons at the bottom right are unfolded.
    pub buttons_open: bool,
    /// While there is no taskbar the map shows the network, sound, battery and notifications.
    pub status_icons: bool,
    /// Off: started at sign-in, it ends again at once.
    pub start_with_windows: bool,
    pub open_at_sign_in: bool,
    /// orbit-wm, the tiling window manager, runs along with the map.
    pub tiling: bool,
    /// Workspace 1 stays a normal non-tiled desktop fallback for games and orphaned windows.
    pub workspace1_desktop: bool,
    /// Show Explorer's taskbar only on Workspace 1 while tiling is active.
    pub taskbar_on_workspace1: bool,
    /// Explorer's taskbar is off the screen while the map runs.
    pub hide_taskbar: bool,
    /// Holding the pointer at the bottom centre opens home after this many ms; 0 = off. Not set:
    /// see [`Config::bottom_home`].
    pub bottom_home_ms: Option<u32>,
    /// Holding Alt until the map has settled, without picking a window, keeps the map open.
    pub hold_to_stay: bool,
    pub motion: Motion,
    /// Fine tuning on top of the motion preset.
    pub motion_speed: f64,
    /// Zoom per wheel notch, 1 = default.
    pub wheel_zoom: f64,
    pub wheel_mode: WheelMode,
    /// Covered windows keep drawing while the map is open, so that their previews stay live.
    pub live_previews: bool,
    /// Image behind the map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    /// It is that of Windows, also when Windows gets another one. Not set: in settings from before this was asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper_follows: Option<bool>,
    /// How much of the wallpaper the theme colour covers, 0 to 1.
    pub wallpaper_dim: f64,
    #[serde(skip_serializing_if = "Visual::is_default")]
    pub visualiser: Visual,
    pub groups: Vec<String>,
    /// Blocks that the user took off home, by id.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
    /// Sets of games that are not shown, by title.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub games_hidden: Vec<String>,
    /// Blocks the user has moved, by layout and block id: x, y, width, height in world units.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub placed: BTreeMap<String, BTreeMap<String, [f64; 4]>>,
    pub docks: Vec<Dock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widgets: Vec<Widget>,
    pub pins: Vec<Pin>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "minimal_nord".into(),
            accent: None,
            view: View::Stellar,
            alt_tab: true,
            alt_tab_style: AltTabStyle::Fly,
            win_key: true,
            scroll_opens: true,
            inline_photo_viewer: true,
            small_instant: false,
            controller: true,
            input: Input::Auto,
            home_handle: true,
            touch_keyboard: true,
            guide_seen: false,
            controller_explained: false,
            buttons_open: false,
            status_icons: true,
            start_with_windows: true,
            open_at_sign_in: true,
            tiling: false,
            workspace1_desktop: false,
            taskbar_on_workspace1: false,
            hide_taskbar: false,
            bottom_home_ms: None,
            hold_to_stay: true,
            motion: Motion::Calm,
            motion_speed: 1.0,
            wheel_zoom: 1.2,
            wheel_mode: WheelMode::Settle,
            live_previews: true,
            wallpaper: None,
            wallpaper_follows: None,
            wallpaper_dim: 0.0,
            visualiser: Visual::default(),
            groups: vec![],
            hidden: vec![],
            games_hidden: vec![],
            placed: BTreeMap::new(),
            docks: vec![],
            widgets: vec![],
            pins: vec![],
        }
    }
}

/// Puts a name on a list, or takes it off.
fn set(list: &mut Vec<String>, name: &str, on: bool) {
    list.retain(|n| n != name);
    if on {
        list.push(name.into());
    }
}

impl Config {
    /// How long the pointer is held at the bottom edge until home opens; 0 = never. Unless the
    /// user chose, only without a taskbar: its Start button and apps are in the same place.
    pub fn bottom_home(&self, barless: bool) -> u32 {
        self.bottom_home_ms.unwrap_or(if barless { 400 } else { 0 })
    }

    pub fn shows(&self, block: &str) -> bool {
        !self.hidden.iter().any(|h| h == block)
    }

    pub fn show_block(&mut self, id: &str, on: bool) {
        set(&mut self.hidden, id, !on);
    }

    pub fn shows_games(&self, title: &str) -> bool {
        !self.games_hidden.iter().any(|h| h == title)
    }

    pub fn show_games(&mut self, title: &str, on: bool) {
        set(&mut self.games_hidden, title, !on);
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

    /// Moves an existing pin (matching `target`) into `group`, deduplicating if already there.
    pub fn move_pin(&mut self, target: &Target, group: Option<String>) -> bool {
        if let Some(g) = group.as_ref().filter(|g| !self.groups.contains(g)) {
            self.groups.push(g.clone());
        }
        let Some(pos) = self.pins.iter().position(|p| p.target == *target) else { return false };
        if self.pins[pos].group == group { return false; }
        let mut moved = self.pins.remove(pos);
        moved.group = group;
        if !self.pins.iter().any(|p| p.target == moved.target && p.group == moved.group) {
            self.pins.push(moved);
        }
        true
    }

    /// Removes a pin group and moves any pins inside it back to the main Pinned block.
    pub fn delete_group(&mut self, name: &str) -> bool {
        let before = self.groups.len();
        self.groups.retain(|g| g != name);
        let mut moved = false;
        for p in self.pins.iter_mut().filter(|p| p.group.as_deref() == Some(name)) {
            (p.group, moved) = (None, true);
        }
        self.hidden.retain(|h| h != &format!("group:{name}"));
        self.groups.len() != before || moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::R;

    #[test]
    fn blocks_and_games_can_be_put_away_and_brought_back() {
        let mut c = Config::default();
        c.show_block("recent", false);
        c.show_block("recent", false);
        c.show_games("Favorites", false);
        let mut c = Config::parse(&c.to_toml()).unwrap();
        assert!(c.hidden == ["recent"] && !c.shows("recent") && c.shows("games") && !c.shows_games("Favorites"));
        c.show_block("recent", true);
        c.show_games("Favorites", true);
        assert_eq!(c, Config::default());
    }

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
        let c = Config::parse("alt_tab = false\ngroups = []").unwrap();
        assert_eq!(c, Config { alt_tab: false, ..Config::default() });
        assert!(c.hold_to_stay && c.motion_speed == 1.0);
    }

    #[test]
    fn the_bottom_edge_leaves_a_taskbar_alone_unless_asked() {
        let c = Config::parse("").unwrap();
        assert_eq!((c.bottom_home(false), c.bottom_home(true)), (0, 400));
        for ms in [0, 250] {
            let c = Config::parse(&format!("bottom_home_ms = {ms}")).unwrap();
            assert_eq!((c.bottom_home(false), c.bottom_home(true)), (ms, ms));
            assert_eq!(Config::parse(&c.to_toml()).unwrap(), c);
        }
    }

    #[test]
    fn blocks_keep_their_place_per_layout() {
        let mut c = Config::default();
        c.place("dock:left:zen.exe --new", R::new(1.0, -2.0, 300.04, 200.0), false);
        let mut c: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(c.place_of("dock:left:zen.exe --new", false), Some(R::new(1.0, -2.0, 300.0, 200.0)));
        // Upright it has not been moved, and moving it there leaves the other place alone.
        assert_eq!(c.place_of("dock:left:zen.exe --new", true), None);
        c.place("dock:left:zen.exe --new", R::new(5.0, 5.0, 90.0, 90.0), true);
        assert!(c.unplace("dock:left:zen.exe --new", true) && c.place_of("dock:left:zen.exe --new", false).is_some());
        c.view = View::Matrix;
        assert_eq!(c.place_of("dock:left:zen.exe --new", false), None);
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
    fn pins_move_between_groups_and_deleting_a_group_keeps_its_pins() {
        let mut c = Config::default();
        let t = Target::Folder { path: r"H:\Projects".into() };
        assert!(c.pin(Pin { title: "Projects".into(), target: t.clone(), group: None }));
        assert!(c.move_pin(&t, Some("Work".into())));
        assert!(!c.move_pin(&t, Some("Work".into())));
        assert_eq!(c.groups, ["Work"]);
        assert_eq!(c.pins[0].group.as_deref(), Some("Work"));
        assert!(c.delete_group("Work"));
        assert!(c.groups.is_empty() && c.pins.len() == 1 && c.pins[0].group.is_none());
    }
}
