use serde::{Deserialize, Serialize};

use crate::config::{AltTabStyle, Colours, Dock, Effect, Frames, Input, Motion, Pin, Side, Strength, Target, View, WheelMode};
use crate::theme::parse_hex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerPlan {
    PowerSaver,
    Balanced,
    HighPerformance,
}

/// What a taskbar opens; here the map does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    QuickSettings,
    Notifications,
    /// The icons of programs running in the background.
    Tray,
    /// The volume and where sound comes out.
    Sound,
    BarSettings,
    Record,
    Snip,
}

/// Everything the palette, keyboard and AI can ask for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    Theme { id: String },
    Accent { hex: String },
    View { view: View },
    Pin { pin: Pin },
    Group { name: String },
    PowerPlan { plan: PowerPlan },
    DarkMode { on: bool },
    GameMode { on: bool },
    AltTab { on: bool },
    AltTabStyle { style: AltTabStyle },
    WheelMode { mode: WheelMode },
    /// Lets the user pick a part of the screen.
    #[serde(skip)]
    Screenshot,
    HoldToStay { on: bool },
    Motion { preset: Motion },
    /// Multiplies the motion speed.
    MotionSpeed { by: f64 },
    /// Multiplies the zoom per wheel notch.
    WheelZoom { by: f64 },
    Dock { dock: Dock },
    Undock { command: String },
    LivePreviews { on: bool },
    WinKey { on: bool },
    ScrollOpens { on: bool },
    InlinePhotoViewer { on: bool },
    AddWidget { kind: String, side: Side, title: String },
    RemoveWidget { id: String },
    MoveWidget { id: String, side: Side },
    SmallInstant { on: bool },
    Controller { on: bool },
    Input { input: Input },
    HomeHandle { on: bool },
    TouchKeyboard { on: bool },
    /// Shows what fingers can do.
    Guide,
    /// Shows what a taskbar has at its right end, while there is none.
    StatusIcons { on: bool },
    /// Unfolds the buttons at the bottom right.
    Buttons { on: bool },
    OpenAtSignIn { on: bool },
    StartWithWindows { on: bool },
    /// Starts or ends orbit-wm. Not for a model: it moves every window.
    #[serde(skip)]
    Tiling { on: bool },
    #[serde(skip)]
    Workspace1Desktop { on: bool },
    #[serde(skip)]
    TaskbarOnWorkspace1 { on: bool },
    HideTaskbar { on: bool },
    /// Holding the pointer at the bottom centre opens home after `ms` (0 = off, none = only
    /// while there is no taskbar).
    BottomHome { ms: Option<u32> },
    #[serde(skip)]
    Panel { panel: Panel },
    /// Keeps WinRust's bar on the screen, or not.
    #[serde(skip)]
    ShowBar { on: bool },
    /// Takes a block off home, or brings it back.
    #[serde(skip)]
    ShowBlock { id: String, on: bool },
    /// The same for a set of games in their block.
    #[serde(skip)]
    GameSet { title: String, on: bool },
    /// Puts the blocks of the current layout back where they belong.
    ResetBlocks,
    /// An image file behind the map, or none.
    Wallpaper { path: Option<String> },
    /// Whatever Windows has, also when that changes.
    WallpaperOfWindows,
    WallpaperDim { by: f64 },
    /// How home moves to what the computer plays.
    Visualiser { effect: Effect },
    VisualColours { colours: Colours },
    VisualStrength { strength: Strength },
    VisualFrames { frames: Frames },
    VisualCalm { on: bool },
    VisualPlayersOnly { on: bool },
    Undo,
    Redo,
    Rescan,
    PowerToys,
    // Session control is typed by a person, never accepted from a model.
    #[serde(skip)]
    AdminWindows { on: bool },
    #[serde(skip)]
    Lock,
    #[serde(skip)]
    Sleep,
    #[serde(skip)]
    Restart,
    #[serde(skip)]
    ShutDown,
    #[serde(skip)]
    Quit,
}

/// One step of "faster" or "stronger".
pub const TUNE: f64 = 1.2;

/// Fixed palette entries. The bool marks commands that need a deliberate query to show up.
pub fn catalog(themes: &[(String, String)]) -> Vec<(String, Command, bool)> {
    use Command::*;
    let mut v: Vec<(String, Command, bool)> =
        self::View::ALL.iter().map(|&view| (format!("View: {}", view.label()), View { view }, false)).collect();
    v.extend(themes.iter().map(|(id, name)| (format!("Theme: {name}"), Theme { id: id.clone() }, false)));
    let mut add = |t: &str, c, careful| v.push((t.into(), c, careful));
    add("Power plan: High performance", PowerPlan { plan: self::PowerPlan::HighPerformance }, false);
    add("Power plan: Balanced", PowerPlan { plan: self::PowerPlan::Balanced }, false);
    add("Power plan: Power saver", PowerPlan { plan: self::PowerPlan::PowerSaver }, false);
    add("Windows dark mode", DarkMode { on: true }, false);
    add("Windows light mode", DarkMode { on: false }, false);
    add("Game Mode on", GameMode { on: true }, false);
    add("Game Mode off", GameMode { on: false }, false);
    add("Alt+Tab: use WinOrbit", AltTab { on: true }, false);
    add("Alt+Tab: use Windows default", AltTab { on: false }, false);
    add("Take a screenshot", Screenshot, false);
    for mode in self::WheelMode::ALL {
        add(&format!("Scrolling: {}", mode.label()), WheelMode { mode }, false);
    }
    for style in self::AltTabStyle::ALL {
        add(&format!("Alt+Tab animation: {}", style.label()), AltTabStyle { style }, false);
    }
    add("Alt+Tab: holding it keeps the map open", HoldToStay { on: true }, false);
    add("Alt+Tab: releasing always switches", HoldToStay { on: false }, false);
    for preset in self::Motion::ALL {
        add(&format!("Motion: {}", preset.label()), Motion { preset }, false);
    }
    add("Motion: faster", MotionSpeed { by: TUNE }, false);
    add("Motion: slower", MotionSpeed { by: 1.0 / TUNE }, false);
    add("Wheel zoom: stronger", WheelZoom { by: TUNE }, false);
    add("Wheel zoom: gentler", WheelZoom { by: 1.0 / TUNE }, false);
    add("Live window previews: on", LivePreviews { on: true }, false);
    add("Live window previews: off", LivePreviews { on: false }, false);
    add("Windows key opens home: on", WinKey { on: true }, false);
    add("Windows key opens home: off", WinKey { on: false }, false);
    add("Scrolling into something opens it: on", ScrollOpens { on: true }, false);
    add("Scrolling into something opens it: off", ScrollOpens { on: false }, false);
    add("View photos, videos and PDFs in home: on", InlinePhotoViewer { on: true }, false);
    add("View photos, videos and PDFs in home: off", InlinePhotoViewer { on: false }, false);
    add("Add sticky note on left", AddWidget { kind: "note".into(), side: Side::Left, title: "Sticky Note".into() }, false);
    add("Add sticky note on right", AddWidget { kind: "note".into(), side: Side::Right, title: "Sticky Note".into() }, false);
    add("Add to-do list on left", AddWidget { kind: "todo".into(), side: Side::Left, title: "To-Do".into() }, false);
    add("Add to-do list on right", AddWidget { kind: "todo".into(), side: Side::Right, title: "To-Do".into() }, false);
    add("Start with Windows: on", StartWithWindows { on: true }, false);
    add("Start with Windows: off", StartWithWindows { on: false }, false);
    add("Open at sign-in: on", OpenAtSignIn { on: true }, false);
    add("Open at sign-in: off", OpenAtSignIn { on: false }, false);
    add("Game controller: on", Controller { on: true }, false);
    add("Game controller: off", Controller { on: false }, false);
    add("Touch: show the gestures", Guide, false);
    for input in self::Input::ALL {
        add(&format!("Size of the controls: {}", input.label()), Input { input }, false);
    }
    for (word, on) in [("on", true), ("off", false)] {
        add(&format!("Touch: bar at the bottom that leads home: {word}"), HomeHandle { on }, false);
        add(&format!("Touch: keyboard on the screen: {word}"), TouchKeyboard { on }, false);
    }
    add("Small windows switch instantly: on", SmallInstant { on: true }, false);
    add("Small windows switch instantly: off", SmallInstant { on: false }, false);
    add("Tiling window manager: on", Tiling { on: true }, false);
    add("Tiling window manager: off", Tiling { on: false }, false);
    add("Workspace 1 as non-tiled desktop: on", Workspace1Desktop { on: true }, false);
    add("Workspace 1 as non-tiled desktop: off", Workspace1Desktop { on: false }, false);
    add("Show taskbar only on Workspace 1: on", TaskbarOnWorkspace1 { on: true }, false);
    add("Show taskbar only on Workspace 1: off", TaskbarOnWorkspace1 { on: false }, false);
    add("Windows taskbar: hide", HideTaskbar { on: true }, false);
    add("Windows taskbar: show", HideTaskbar { on: false }, false);
    add("Bottom edge opens home: only without a taskbar", BottomHome { ms: None }, false);
    add("Bottom edge opens home: off", BottomHome { ms: Some(0) }, false);
    for (label, ms) in [("0.1 s", 100), ("0.25 s", 250), ("0.4 s", 400), ("0.7 s", 700), ("1.2 s", 1200)] {
        add(&format!("Bottom edge opens home: {label}"), BottomHome { ms: Some(ms) }, false);
    }
    add("Quick settings: Wi-Fi, Bluetooth, volume", Panel { panel: self::Panel::QuickSettings }, false);
    add("Notifications and calendar", Panel { panel: self::Panel::Notifications }, false);
    add("Tray icons", Panel { panel: self::Panel::Tray }, false);
    add("Sound: volume and output device", Panel { panel: self::Panel::Sound }, false);
    add("Sound, network and battery icons: on", StatusIcons { on: true }, false);
    add("Sound, network and battery icons: off", StatusIcons { on: false }, false);
    add("Bottom buttons: show", Buttons { on: true }, false);
    add("Bottom buttons: fold away", Buttons { on: false }, false);
    add("Record the screen", Panel { panel: self::Panel::Record }, false);
    add("Taskbar settings", Panel { panel: self::Panel::BarSettings }, false);
    add("WinRust bar: show", ShowBar { on: true }, false);
    add("WinRust bar: hide", ShowBar { on: false }, false);
    add("Reset block positions", ResetBlocks, false);
    add("Wallpaper: none", Wallpaper { path: None }, false);
    add("Wallpaper: same as Windows", WallpaperOfWindows, false);
    add("Wallpaper: brighter", WallpaperDim { by: -0.1 }, false);
    add("Wallpaper: dimmer", WallpaperDim { by: 0.1 }, false);
    for effect in self::Effect::ALL {
        add(&format!("Visualiser: {}", effect.label()), Visualiser { effect }, false);
    }
    for colours in self::Colours::ALL {
        add(&format!("Visualiser colours: {}", colours.label()), VisualColours { colours }, false);
    }
    for strength in self::Strength::ALL {
        add(&format!("Visualiser strength: {}", strength.label()), VisualStrength { strength }, false);
    }
    for frames in self::Frames::ALL {
        add(&format!("Visualiser frames per second: {}", frames.label()), VisualFrames { frames }, false);
    }
    add("Visualiser calm mode: on", VisualCalm { on: true }, false);
    add("Visualiser calm mode: off", VisualCalm { on: false }, false);
    add("Visualiser: only while a player is playing", VisualPlayersOnly { on: true }, false);
    add("Visualiser: with any sound", VisualPlayersOnly { on: false }, false);
    add("Alt+Tab over administrator windows: on", AdminWindows { on: true }, false);
    add("Alt+Tab over administrator windows: off", AdminWindows { on: false }, false);
    add("Undo", Undo, false);
    add("Redo", Redo, false);
    add("Rescan apps and games", Rescan, false);
    add("PowerToys Command Palette", PowerToys, false);
    add("Lock", Lock, true);
    add("Sleep", Sleep, true);
    add("Restart Windows", Restart, true);
    add("Shut down Windows", ShutDown, true);
    add("Quit WinOrbit", Quit, false);
    v
}

/// Typed commands that carry an argument: `pin <path|url|exe>`, `group <name>`, `#rrggbb`.
pub fn parse(input: &str, is_dir: impl Fn(&str) -> bool) -> Option<(String, Command)> {
    let s = input.trim();
    if parse_hex(s).is_some() {
        return Some((format!("Accent {s}"), Command::Accent { hex: s.into() }));
    }
    let (verb, rest) = s.split_once(' ')?;
    let rest = rest.trim().trim_matches('"');
    if rest.is_empty() {
        return None;
    }
    match verb.to_lowercase().as_str() {
        "pin" => {
            let pin = pin_for(rest, is_dir(rest));
            Some((format!("Pin {}", pin.title), Command::Pin { pin }))
        }
        "group" => Some((format!("Create group {rest}"), Command::Group { name: rest.into() })),
        "bottom" => {
            let ms = if rest.eq_ignore_ascii_case("off") { 0 } else { rest.parse::<u32>().ok()?.min(5000) };
            let label = if ms == 0 { "Bottom edge opens home: off".into() } else { format!("Bottom edge opens home: {ms} ms") };
            Some((label, Command::BottomHome { ms: Some(ms) }))
        }
        _ => None,
    }
}

pub fn pin_for(target: &str, is_dir: bool) -> Pin {
    let t = target.trim_end_matches(['\\', '/']);
    let last = t.rsplit(['\\', '/']).next().filter(|s| !s.is_empty()).unwrap_or(t);
    let title = match t.split_once("://") {
        Some((_, rest)) => rest.split('/').next().unwrap_or(rest).trim_start_matches("www.").to_string(),
        None if is_dir => last.to_string(),
        None => last.rsplit_once('.').map_or(last, |p| p.0).to_string(),
    };
    let target = if is_dir {
        // "C:" alone means the current directory on C:, not its root.
        let path = if t.ends_with(':') { format!("{t}\\") } else { t.to_string() };
        Target::Folder { path }
    } else {
        Target::Open { command: target.into(), args: vec![] }
    };
    Pin { title, target, group: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_argument_commands() {
        let dir = |p: &str| p.starts_with("H:");
        let (_, Command::Pin { pin }) = parse(r#"pin "H:\Projects\""#, dir).unwrap() else { panic!() };
        assert_eq!((pin.title.as_str(), &pin.target), ("Projects", &Target::Folder { path: r"H:\Projects".into() }));
        let (_, Command::Pin { pin }) = parse("pin https://www.github.com/rust", dir).unwrap() else { panic!() };
        assert_eq!(pin.title, "github.com");
        assert!(matches!(parse("#ff8800", dir), Some((_, Command::Accent { .. }))));
        assert!(matches!(parse("bottom 300", dir), Some((_, Command::BottomHome { ms: Some(300) }))));
        assert!(matches!(parse("bottom off", dir), Some((_, Command::BottomHome { ms: Some(0) }))));
        assert!(parse("pinball", dir).is_none());
        assert!(parse("#ff88", dir).is_none());
    }

    #[test]
    fn a_model_cannot_request_session_control() {
        assert!(toml::from_str::<Command>("op = \"undo\"").is_ok());
        for op in ["quit", "restart", "shut_down", "lock", "sleep"] {
            assert!(toml::from_str::<Command>(&format!("op = \"{op}\"")).is_err(), "{op}");
        }
    }
}
