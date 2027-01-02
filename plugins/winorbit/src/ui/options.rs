//! The Options menu.
use orbit_core::command::{Panel, TUNE};
use orbit_core::config::{Colours, Effect, Frames, Strength, Target, Visual};
use orbit_core::{AltTabStyle, Command, Config, Input, Motion, View, WheelMode};

use super::hud::Action;
use super::map::Map;
use crate::sys::menu::{item, Entry};
use crate::sys::{keys, settings, tiling, touch, winrust};

use super::world::Thing;

impl Map {
    /// Everything in the Options menu, with the current choices ticked.
    pub fn options(&self) -> Vec<Entry<Action>> {
        let c = &self.cfg;
        let run = |label: &str, on: bool, cmd: Command| Entry::Item(label.into(), on, Action::Run(cmd));
        let mut motion: Vec<_> =
            Motion::ALL.iter().map(|&m| run(m.label(), c.motion == m, Command::Motion { preset: m })).collect();
        motion.push(Entry::Line);
        for (label, by) in [("Faster", TUNE), ("Slower", 1.0 / TUNE)] {
            motion.push(run(label, false, Command::MotionSpeed { by }));
        }
        let mut wheel: Vec<_> =
            WheelMode::ALL.iter().map(|&m| run(m.label(), c.wheel_mode == m, Command::WheelMode { mode: m })).collect();
        wheel.push(Entry::Line);
        for (label, by) in [("Zoom more per notch", TUNE), ("Zoom less per notch", 1.0 / TUNE)] {
            wheel.push(run(label, false, Command::WheelZoom { by }));
        }
        let mut alt: Vec<_> = AltTabStyle::ALL
            .iter()
            .map(|&s| run(s.label(), c.alt_tab_style == s, Command::AltTabStyle { style: s }))
            .collect();
        alt.push(Entry::Line);
        alt.push(run("Small windows switch instantly", c.small_instant, Command::SmallInstant { on: !c.small_instant }));
        alt.push(run("Holding it keeps the map open", c.hold_to_stay, Command::HoldToStay { on: !c.hold_to_stay }));
        alt.push(run("Use WinOrbit for Alt+Tab", c.alt_tab, Command::AltTab { on: !c.alt_tab }));
        let admin = keys::installed();
        alt.push(run("Work over administrator windows", admin, Command::AdminWindows { on: !admin }));
        let mut paper = vec![item("Choose a picture…", Action::PickWallpaper)];
        if let Some(p) = settings::windows_wallpaper() {
            paper.push(run("Same as Windows", crate::host::follows(c, Some(&p)), Command::WallpaperOfWindows));
        }
        paper.push(run("None", c.wallpaper.is_none(), Command::Wallpaper { path: None }));
        if let Some(p) = &c.wallpaper {
            paper.push(Entry::Line);
            paper.push(run("Brighter", false, Command::WallpaperDim { by: -0.1 }));
            paper.push(run("Dimmer", false, Command::WallpaperDim { by: 0.1 }));
            paper.push(item("Use for Windows too", Action::WindowsWallpaper(p.as_str().into())));
        }
        let mut views: Vec<_> = View::ALL.iter().map(|&v| run(v.label(), c.view == v, Command::View { view: v })).collect();
        views.push(Entry::Line);
        views.push(run("Show sound, network and more", c.status_icons, Command::StatusIcons { on: !c.status_icons }));
        views.push(run("Show all bottom buttons", c.buttons_open, Command::Buttons { on: !c.buttons_open }));
        views.push(run("Reset block positions", false, Command::ResetBlocks));
        let edge = |label: &str, ms| run(label, c.bottom_home_ms == ms, Command::BottomHome { ms });
        let mut bottom = vec![edge("Only without a taskbar", None), edge("Off", Some(0)), Entry::Line];
        let presets = [("0.1 s", 100), ("0.25 s", 250), ("0.4 s", 400), ("0.7 s", 700), ("1.2 s", 1200)];
        for (label, ms) in presets {
            bottom.push(edge(label, Some(ms)));
        }
        if let Some(ms) = c.bottom_home_ms.filter(|ms| *ms > 0 && !presets.iter().any(|p| p.1 == *ms)) {
            bottom.push(edge(&format!("{ms} ms"), Some(ms)));
        }
        let behaviour = vec![
            run("Windows key opens home", c.win_key, Command::WinKey { on: !c.win_key }),
            Entry::Sub("Bottom edge opens home".into(), bottom),
            run("One more scroll opens things", c.scroll_opens, Command::ScrollOpens { on: !c.scroll_opens }),
            run("View photos, videos and PDFs in home", c.inline_photo_viewer, Command::InlinePhotoViewer { on: !c.inline_photo_viewer }),
            run("Live window previews", c.live_previews, Command::LivePreviews { on: !c.live_previews }),
            run("Game controller", c.controller, Command::Controller { on: !c.controller }),
            Entry::Line,
            run("Start with Windows", c.start_with_windows, Command::StartWithWindows { on: !c.start_with_windows }),
            run("Open at sign-in", c.open_at_sign_in, Command::OpenAtSignIn { on: !c.open_at_sign_in }),
        ];
        let theme = |t: &orbit_core::theme::NamedTheme| run(&t.name, c.theme == t.id, Command::Theme { id: t.id.clone() });
        let themes = self.themes.iter().map(theme).collect();
        vec![
            Entry::Sub("Motion".into(), motion),
            Entry::Sub("Scrolling".into(), wheel),
            Entry::Sub("Alt+Tab".into(), alt),
            Entry::Sub("Touch and mouse".into(), input_rows(c)),
            Entry::Sub("Layout".into(), views),
            Entry::Sub("Blocks".into(), self.block_rows()),
            Entry::Sub("Theme".into(), themes),
            Entry::Sub("Wallpaper".into(), paper),
            Entry::Sub("Visualiser".into(), visual_rows(&c.visualiser)),
            Entry::Sub("Taskbar".into(), taskbar_rows(c)),
            Entry::Sub("Tiling".into(), tiling_rows(c)),
            Entry::Sub("Behaviour".into(), behaviour),
            Entry::Line,
            Entry::Sub("Pin apps & folders".into(), super::pin_menu::add_to_group_entries(self, None)),
            Entry::Sub("Widgets (Notes, To-Do)".into(), super::widgets::manage_widget_submenu(c)),
            item("Show an app on the left…", Action::Type("left ")),
            item("Show an app on the right…", Action::Type("right ")),
            item("New group of pins…", Action::Type("group ")),
            Entry::Line,
            run("Take a screenshot", false, Command::Screenshot),
            run("Rescan apps and games", false, Command::Rescan),
            run("Quit WinOrbit", false, Command::Quit),
        ]
    }
}

/// How large the controls are, and what only fingers need.
fn input_rows(c: &Config) -> Vec<Entry<Action>> {
    let run = |label: &str, on: bool, cmd: Command| Entry::Item(label.into(), on, Action::Run(cmd));
    let mut rows: Vec<_> = Input::ALL.iter().map(|&i| run(i.label(), c.input == i, Command::Input { input: i })).collect();
    if touch::has_screen() {
        rows.push(Entry::Line);
        rows.push(run("Bar at the bottom that leads home", c.home_handle, Command::HomeHandle { on: !c.home_handle }));
        rows.push(run("Keyboard on the screen", c.touch_keyboard, Command::TouchKeyboard { on: !c.touch_keyboard }));
        rows.push(Entry::Line);
        rows.push(run("Show the gestures", false, Command::Guide));
    }
    rows
}

/// What home does while music plays.
fn visual_rows(v: &Visual) -> Vec<Entry<Action>> {
    let run = |label: &str, on: bool, cmd: Command| Entry::Item(label.into(), on, Action::Run(cmd));
    let mut rows: Vec<_> = Effect::ALL.iter().map(|&e| run(e.label(), v.effect == e, Command::Visualiser { effect: e })).collect();
    let colours = Colours::ALL.iter().map(|&c| run(c.label(), v.colours == c, Command::VisualColours { colours: c })).collect();
    let strength = Strength::ALL.iter().map(|&s| run(s.label(), v.strength == s, Command::VisualStrength { strength: s })).collect();
    let frames = Frames::ALL.iter().map(|&f| run(f.label(), v.frames == f, Command::VisualFrames { frames: f })).collect();
    rows.extend([
        Entry::Line,
        Entry::Sub("Colours of the ring".into(), colours),
        Entry::Sub("Strength".into(), strength),
        Entry::Sub("Frames per second".into(), frames),
        run("Calm, without flashes", v.calm, Command::VisualCalm { on: !v.calm }),
        run("Only while a player is playing", v.players_only, Command::VisualPlayersOnly { on: !v.players_only }),
    ]);
    rows
}

/// orbit-wm. Ticked while it runs, however it was started.
fn tiling_rows(c: &Config) -> Vec<Entry<Action>> {
    let on = tiling::running();
    let mut rows = vec![
        Entry::Item("Tile windows".into(), on, Action::Run(Command::Tiling { on: !on })),
        Entry::Item("Workspace 1 as non-tiled desktop".into(), c.workspace1_desktop, Action::Run(Command::Workspace1Desktop { on: !c.workspace1_desktop })),
    ];
    if !winrust::running() {
        rows.push(Entry::Item("Show taskbar only on Workspace 1".into(), c.taskbar_on_workspace1, Action::Run(Command::TaskbarOnWorkspace1 { on: !c.taskbar_on_workspace1 })));
    }
    if let Some(p) = tiling::config() {
        // Windows knows no program for .conf files
        let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let notepad = Target::Open { command: format!(r"{sys}\System32\notepad.exe"), args: vec![p.to_string_lossy().into()] };
        rows.push(item("Shortcuts, gaps and borders…", Action::Open(Thing::Link(notepad))));
    }
    rows
}

/// The options about the taskbar, and what it would open.
fn taskbar_rows(c: &Config) -> Vec<Entry<Action>> {
    let open = |label: &str, panel| item(label, Action::Run(Command::Panel { panel }));
    let mut rows = vec![
        open("Quick settings", Panel::QuickSettings),
        open("Notifications and calendar", Panel::Notifications),
        open("Sound", Panel::Sound),
        open("Record the screen", Panel::Record),
        Entry::Line,
    ];
    if winrust::running() {
        rows.insert(2, open("Tray icons", Panel::Tray));
        let shown = winrust::bar_shown();
        rows.push(Entry::Item("Show WinRust's bar".into(), shown, Action::Run(Command::ShowBar { on: !shown })));
        rows.push(open("Bar settings", Panel::BarSettings));
    } else {
        if crate::sys::swap::explorer_running() {
            rows.insert(2, open("Tray icons", Panel::Tray));
        }
        let hidden = c.hide_taskbar;
        rows.push(Entry::Item("Hide the Windows taskbar".into(), hidden, Action::Run(Command::HideTaskbar { on: !hidden })));
        rows.push(Entry::Item("Show taskbar only on Workspace 1".into(), c.taskbar_on_workspace1, Action::Run(Command::TaskbarOnWorkspace1 { on: !c.taskbar_on_workspace1 })));
        rows.push(open("Taskbar settings", Panel::BarSettings));
    }
    rows
}
