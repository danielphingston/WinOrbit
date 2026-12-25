//! Menus drawn by the map itself, so they look like it and nothing waits while one is open.
use orbit_core::command::{Panel, TUNE};
use orbit_core::{AltTabStyle, Command, Motion, Spring, View, WheelMode, R, V2};

use super::a;
use super::cards::Hit;
use super::hud::Action;
use super::map::Map;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::sys::menu::{item, Entry};
use crate::sys::{keys, settings, winrust};

#[derive(Default)]
pub struct Menu {
    pub open: bool,
    /// Shows the options, which are read again after every change.
    pub options: bool,
    entries: Vec<Entry<Action>>,
    /// Submenus entered so far.
    path: Vec<usize>,
    /// A corner of the menu; it opens towards the middle of the screen.
    at: V2,
    pub sel: Option<usize>,
    show: Spring,
    height: Spring,
}

impl Menu {
    pub fn open(&mut self, at: V2, options: bool, entries: Vec<Entry<Action>>) {
        *self = Menu { open: true, options, entries, at, ..Default::default() };
    }

    pub fn refresh(&mut self, entries: Vec<Entry<Action>>) {
        self.entries = entries;
    }

    pub fn visible(&self) -> bool {
        self.open || self.show.x > 0.01
    }

    /// Whether this is a submenu.
    pub fn nested(&self) -> bool {
        !self.path.is_empty()
    }

    fn level(&self) -> (&str, &[Entry<Action>]) {
        let mut now = ("", &self.entries[..]);
        for &i in &self.path {
            if let Some(Entry::Sub(name, inner)) = now.1.get(i) {
                now = (name, inner);
            }
        }
        now
    }

    /// One level back, or closed. False if nothing was open.
    pub fn back(&mut self) -> bool {
        match self.path.pop() {
            Some(i) => self.sel = Some(i),
            None => return std::mem::take(&mut self.open),
        }
        true
    }

    /// Chooses a row. Returns what to do, if it is more than entering a submenu.
    pub fn choose(&mut self, i: usize) -> Option<Action> {
        let act = match self.level().1.get(i)? {
            Entry::Item(_, _, act) => act.clone(),
            Entry::Sub(..) => {
                self.path.push(i);
                self.sel = None;
                return None;
            }
            Entry::Line => return None,
        };
        // Settings and sizes invite trying several values.
        let tune = self.options && self.nested() && matches!(act, Action::Run(_)) || matches!(act, Action::Scale(..));
        self.open = tune;
        Some(act)
    }

    /// Moves the highlight with the keyboard.
    pub fn step(&mut self, d: isize) {
        let rows = self.level().1;
        let n = rows.len() as isize;
        let mut i = self.sel.map_or(if d > 0 { -1 } else { n }, |i| i as isize);
        for _ in 0..n {
            i = (i + d).rem_euclid(n);
            if !matches!(rows[i as usize], Entry::Line) {
                self.sel = Some(i as usize);
                return;
            }
        }
    }
}

impl Map {
    /// Opens the options above their button, or closes them.
    pub fn toggle_options(&mut self) {
        if self.menu.open && self.menu.options {
            self.menu.open = false;
            return;
        }
        let button = self.hud_hits.iter().find(|h| h.act == Action::Options).map(|h| V2 { x: h.rect.x, y: h.rect.y });
        let at = button.unwrap_or(V2 { x: self.vp.w, y: self.vp.h - 42.0 * self.s });
        self.menu.open(V2 { x: at.x, y: at.y - 8.0 * self.s }, true, self.options());
    }

    /// Animates the menu. True while it moves.
    pub fn step_menu(&mut self, dt: f64) -> bool {
        let first = self.menu.height.x == 0.0;
        let to = self.menu_height();
        if first {
            self.menu.height = Spring::at(to);
        }
        let m = &mut self.menu;
        m.show.settle(m.open as u8 as f64, 30.0, dt, 0.004) | (m.visible() && m.height.settle(to, 28.0, dt, 0.3))
    }

    fn menu_height(&self) -> f64 {
        let head = if self.menu.nested() { ROW } else { 0.0 };
        let rows: f64 = self.menu.level().1.iter().map(|e| if matches!(e, Entry::Line) { LINE } else { ROW }).sum();
        (head + rows + 2.0 * PAD) * self.s
    }

    pub fn draw_menu(&mut self, g: &mut Gfx) {
        let (s, t, vp) = (self.s, self.theme_now(), self.vp);
        let k = self.menu.show.x.clamp(0.0, 1.0);
        let px = 14.5 * s;
        let (title, rows) = self.menu.level();
        let label = |e: &Entry<Action>| match e {
            Entry::Item(l, ..) | Entry::Sub(l, _) => l.clone(),
            Entry::Line => String::new(),
        };
        let widest = rows.iter().map(|e| g.text_width(&label(e), Font::Body, px)).fold(0.0, f64::max);
        let w = (widest + 84.0 * s).clamp(230.0 * s, 460.0 * s);
        let (h, edge) = (self.menu.height.x, 10.0 * s);
        let at = self.menu.at;
        let x = if at.x + w > vp.w - edge { (vp.w - edge - w).min(at.x) } else { at.x };
        let y = if at.y + h > vp.h - edge { at.y - h } else { at.y };
        let r = R::new(x.max(edge), y.max(edge) + 8.0 * s * (1.0 - k), w, h);
        g.fill(&r.inset(-3.0 * s), 15.0 * s, a(t.bg, 0.35 * k));
        g.fill(&r, 12.0 * s, a(t.card, 0.98 * k));
        g.stroke(&r, 12.0 * s, 1.2 * s, a(t.accent, 0.45 * k));
        let mut hits = vec![Hit { rect: r, act: Action::MenuRow(usize::MAX), thing: None }];
        g.push_clip(&r);
        let glyph = |g: &mut Gfx, ch: &str, x: f64, row: &R, c| {
            let px = 12.0 * s;
            g.text(ch, Font::Icon, px, x, row.center().y - px * 0.5, 30.0 * s, Align::Center, c);
        };
        let row = |y: f64| R::new(r.x + PAD * s, y, w - 2.0 * PAD * s, ROW * s);
        let ty = |row: &R| row.center().y - px * 0.68;
        let mut y = r.y + PAD * s;
        if self.menu.nested() {
            let rr = row(y);
            if self.menu.sel == Some(BACK) {
                g.fill(&rr, 8.0 * s, a(t.accent, 0.16 * k));
            }
            glyph(g, "\u{E76B}", rr.x + 17.0 * s, &rr, a(t.accent, k));
            g.text(title, Font::Bold, px, rr.x + 34.0 * s, ty(&rr), w, Align::Left, a(t.text, k));
            hits.push(Hit { rect: rr, act: Action::MenuBack, thing: None });
            y += ROW * s;
        }
        for (i, e) in rows.iter().enumerate() {
            if matches!(e, Entry::Line) {
                g.fill(&R::new(r.x + 14.0 * s, y + LINE * s / 2.0, w - 28.0 * s, s), 0.0, a(t.border, 0.7 * k));
                y += LINE * s;
                continue;
            }
            let rr = row(y);
            if self.menu.sel == Some(i) {
                g.fill(&rr, 8.0 * s, a(t.accent, 0.16 * k));
            }
            let on = matches!(e, Entry::Item(_, true, _));
            if on {
                glyph(g, "\u{E73E}", rr.x + 17.0 * s, &rr, a(t.accent, k));
            }
            let ink = if on { t.accent } else { t.text };
            g.text(&label(e), Font::Body, px, rr.x + 34.0 * s, ty(&rr), w - 70.0 * s, Align::Left, a(ink, k));
            if matches!(e, Entry::Sub(..)) {
                glyph(g, "\u{E76C}", rr.right() - 16.0 * s, &rr, a(t.muted, k));
            }
            hits.push(Hit { rect: rr, act: Action::MenuRow(i), thing: None });
            y += ROW * s;
        }
        g.pop_clip();
        if self.menu.open {
            self.hud_hits.append(&mut hits);
        }
    }

    /// Highlights the row under the cursor. True if that changed something.
    pub fn point_menu(&mut self, p: V2) -> bool {
        let sel = match self.hit(p).map(|h| &h.act) {
            Some(Action::MenuRow(i)) if *i != usize::MAX => Some(*i),
            Some(Action::MenuBack) => Some(BACK),
            _ => None,
        };
        std::mem::replace(&mut self.menu.sel, sel) != sel
    }

    pub fn over_menu(&self, p: V2) -> bool {
        matches!(self.hit(p).map(|h| &h.act), Some(Action::MenuRow(_) | Action::MenuBack))
    }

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
        alt.push(run("Holding it keeps the map open", c.hold_to_stay, Command::HoldToStay { on: !c.hold_to_stay }));
        alt.push(run("Use WinOrbit for Alt+Tab", c.alt_tab, Command::AltTab { on: !c.alt_tab }));
        let admin = keys::installed();
        alt.push(run("Work over administrator windows", admin, Command::AdminWindows { on: !admin }));
        let mut paper = vec![item("Choose a picture…", Action::PickWallpaper)];
        if let Some(p) = settings::windows_wallpaper() {
            let on = c.wallpaper.as_ref() == Some(&p);
            paper.push(run("Same as Windows", on, Command::Wallpaper { path: Some(p) }));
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
        views.push(run("Reset block positions", false, Command::ResetBlocks));
        let theme = |t: &orbit_core::theme::NamedTheme| run(&t.name, c.theme == t.id, Command::Theme { id: t.id.clone() });
        let themes = self.themes.iter().map(theme).collect();
        let mut all = vec![
            Entry::Sub("Motion".into(), motion),
            Entry::Sub("Scrolling".into(), wheel),
            Entry::Sub("Alt+Tab".into(), alt),
            Entry::Sub("Layout".into(), views),
            Entry::Sub("Theme".into(), themes),
            Entry::Sub("Wallpaper".into(), paper),
            run("One more scroll opens things", c.scroll_opens, Command::ScrollOpens { on: !c.scroll_opens }),
            run("Live window previews", c.live_previews, Command::LivePreviews { on: !c.live_previews }),
            run("Windows key opens home", c.win_key, Command::WinKey { on: !c.win_key }),
            Entry::Line,
            item("Pin something…", Action::Type("pin ")),
            item("Show an app on the left…", Action::Type("left ")),
            item("Show an app on the right…", Action::Type("right ")),
            item("New group of pins…", Action::Type("group ")),
            Entry::Line,
            run("Take a screenshot", false, Command::Screenshot),
            run("Rescan apps and games", false, Command::Rescan),
            run("Quit WinOrbit", false, Command::Quit),
        ];
        if winrust::running() {
            all.insert(6, Entry::Sub("WinRust".into(), winrust_rows()));
        }
        all
    }
}

fn winrust_rows() -> Vec<Entry<Action>> {
    let open = |label: &str, panel| item(label, Action::Run(Command::Panel { panel }));
    let shown = winrust::bar_shown();
    vec![
        open("Quick settings", Panel::QuickSettings),
        open("Notifications and calendar", Panel::Notifications),
        open("Tray icons", Panel::Tray),
        open("Record the screen", Panel::Record),
        Entry::Line,
        Entry::Item("Show the bar".into(), shown, Action::Run(Command::ShowBar { on: !shown })),
        open("Bar settings", Panel::BarSettings),
    ]
}

const ROW: f64 = 34.0;
const LINE: f64 = 11.0;
const PAD: f64 = 6.0;
/// Highlight on the row that leads back.
const BACK: usize = usize::MAX;

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Menu {
        let quit = || item("Quit", Action::Run(Command::Quit));
        let sub = Entry::Sub("Motion".into(), vec![item("Undo", Action::Run(Command::Undo))]);
        let mut m = Menu::default();
        m.open(V2::default(), true, vec![sub, Entry::Line, quit()]);
        m
    }

    #[test]
    fn keyboard_skips_lines_and_wraps() {
        let mut m = menu();
        let mut seen = vec![];
        for _ in 0..3 {
            m.step(1);
            seen.push(m.sel.unwrap());
        }
        assert_eq!(seen, [0, 2, 0]);
    }

    #[test]
    fn settings_stay_open_and_the_rest_closes() {
        let mut m = menu();
        assert_eq!(m.choose(0), None);
        assert!(m.nested() && m.open);
        assert_eq!(m.choose(0), Some(Action::Run(Command::Undo)));
        assert!(m.open);
        assert!(m.back() && m.open && !m.nested());
        assert_eq!(m.choose(2), Some(Action::Run(Command::Quit)));
        assert!(!m.open);
    }
}
