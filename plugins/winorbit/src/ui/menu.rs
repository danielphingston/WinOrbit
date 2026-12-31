//! Menus drawn in the map's own style. Submenus open beside their row.
use std::sync::Arc;

use orbit_core::{Command, Spring, R, V2};

use super::a;
use super::cards::Hit;
use super::hud::Action;
use super::map::Map;
use super::world::Thing;
use crate::sys::gfx::{Align, Font, Gfx};
use crate::sys::menu::Entry;

/// Seconds the pointer rests on a row before its submenu opens, and before it closes the
/// submenu of another row. The second is longer: the way into a submenu can cross other rows.
const OPEN_AFTER: f64 = 0.08;
const SWITCH_AFTER: f64 = 0.25;

#[derive(Default)]
pub struct Menu {
    pub open: bool,
    /// Shows the options, which are read again after every change.
    pub options: bool,
    /// The block whose menu this is, and what in it was pointed at.
    pub block: Option<(Arc<str>, Option<Thing>)>,
    /// Quick "Add to Pinned / group" menu, refreshed after every pin.
    pub add_pin: Option<Option<Arc<str>>>,
    pub(super) entries: Vec<Entry<Action>>,
    /// The row whose submenu is open, for every level that has one.
    path: Vec<usize>,
    /// The highlighted row: level and number.
    pub(super) sel: Option<(usize, usize)>,
    /// The level the arrow keys move in.
    level: usize,
    /// Seconds until the submenus follow the pointer.
    wait: Option<f64>,
    /// A corner of the menu; it opens towards the middle of the screen.
    at: V2,
    show: Spring,
    /// How far the last submenu has faded in.
    sub: Spring,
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

    fn rows(&self, level: usize) -> &[Entry<Action>] {
        let mut now = &self.entries[..];
        for &i in self.path.iter().take(level) {
            match now.get(i) {
                Some(Entry::Sub(_, inner)) => now = inner,
                _ => return &[],
            }
        }
        now
    }

    /// Leaves only the submenu of this row open, if it has one.
    fn unfold(&mut self, level: usize, i: usize) {
        self.wait = None;
        if self.path.get(level) == Some(&i) {
            self.path.truncate(level + 1);
            return;
        }
        self.path.truncate(level);
        if matches!(self.rows(level).get(i), Some(Entry::Sub(..))) {
            self.path.push(i);
            self.sub = Spring::at(0.0);
        }
    }

    /// Chooses a row. Returns what to do, if it is more than opening a submenu.
    pub fn choose(&mut self, level: usize, i: usize) -> Option<Action> {
        let act = match self.rows(level).get(i)? {
            Entry::Item(_, _, act) => act.clone(),
            Entry::Sub(..) => {
                self.unfold(level, i);
                return None;
            }
            Entry::Level(..) => Action::Mute,
            Entry::Line => return None,
        };
        // Settings, sizes, and multi-app pinning submenus invite picking several items in a row.
        let shows = matches!(act, Action::Run(Command::ShowBlock { .. } | Command::GameSet { .. } | Command::Pin { .. }));
        let tune = level > 0 && (shows || self.options && matches!(act, Action::Run(_))) || matches!(act, Action::Scale(..) | Action::Mute);
        self.open = tune;
        Some(act)
    }

    /// Enter or the right arrow: chooses the highlighted row, or goes into its submenu.
    pub fn enter(&mut self) -> Option<Action> {
        let (level, i) = self.sel?;
        let act = self.choose(level, i);
        if act.is_none() && self.path.get(level) == Some(&i) {
            self.level = level + 1;
            self.sel = None;
            self.step(1);
        }
        act
    }

    /// One level back. False at the first one.
    pub fn back(&mut self) -> bool {
        if self.level == 0 {
            return false;
        }
        self.level -= 1;
        self.sel = self.path.get(self.level).map(|&i| (self.level, i));
        self.path.truncate(self.level);
        self.wait = None;
        true
    }

    /// Moves the highlight with the keyboard.
    pub fn step(&mut self, d: isize) {
        let level = self.level;
        self.path.truncate(level);
        self.wait = None;
        let rows = self.rows(level);
        let n = rows.len() as isize;
        let mut i = self.sel.filter(|s| s.0 == level).map_or(if d > 0 { -1 } else { n }, |s| s.1 as isize);
        for _ in 0..n {
            i = (i + d).rem_euclid(n);
            if !matches!(rows[i as usize], Entry::Line) {
                self.sel = Some((level, i as usize));
                return;
            }
        }
    }

    /// The pointer is on this row, or on none. True if that changed something.
    fn point(&mut self, row: Option<(usize, usize)>) -> bool {
        if self.sel == row {
            return false;
        }
        self.sel = row;
        self.wait = row.map(|(level, _)| if self.path.len() > level { SWITCH_AFTER } else { OPEN_AFTER });
        self.level = row.map_or(self.level, |r| r.0);
        true
    }

    /// True while something still moves or is about to.
    fn tick(&mut self, dt: f64) -> bool {
        if let (Some(left), Some((level, i))) = (self.wait, self.sel) {
            self.wait = Some(left - dt);
            if left <= dt {
                self.unfold(level, i);
            }
        }
        let fading = self.show.settle(self.open as u8 as f64, 30.0, dt, 0.004) | self.sub.settle(1.0, 34.0, dt, 0.004);
        fading || (self.open && self.wait.is_some())
    }
}

/// Where a menu of this size goes: next to a point, or beside the row it belongs to.
fn spot(size: V2, at: V2, parent: Option<(R, R)>, vp: &R, s: f64) -> R {
    let edge = 10.0 * s;
    let (right, bottom) = (vp.w - edge, vp.h - edge);
    let (x, y) = match parent {
        // The first row lines up with the one that opened it. Slightly over its menu, so that
        // the pointer never crosses a gap.
        Some((menu, row)) => {
            let over = 3.0 * s;
            let beside = menu.right() - over;
            let x = if beside + size.x <= right { beside } else { menu.x + over - size.x };
            (x, (row.y - PAD * s).min(bottom - size.y))
        }
        None => (
            if at.x + size.x > right { (right - size.x).min(at.x) } else { at.x },
            if at.y + size.y > bottom { at.y - size.y } else { at.y },
        ),
    };
    R::new(x.max(edge), y.max(edge), size.x, size.y)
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
        self.menu.visible() && self.menu.tick(dt)
    }

    pub fn draw_menu(&mut self, g: &mut Gfx) {
        let mut hits = vec![];
        let mut parent = None;
        for level in 0..=self.menu.path.len() {
            parent = self.draw_level(g, level, parent, &mut hits);
        }
        if self.menu.open {
            self.hud_hits.append(&mut hits);
        }
    }

    /// Draws one menu. Returns where it is, and its row that has the next one open.
    fn draw_level(&self, g: &mut Gfx, level: usize, parent: Option<(R, R)>, hits: &mut Vec<Hit>) -> Option<(R, R)> {
        let (s, t, m) = (self.s, self.theme_now(), &self.menu);
        let mut k = m.show.x.clamp(0.0, 1.0);
        if level > 0 && level == m.path.len() {
            k *= m.sub.x.clamp(0.0, 1.0);
        }
        let px = 14.5 * s;
        let rows = m.rows(level);
        let label = |e: &Entry<Action>| match e {
            Entry::Item(l, ..) | Entry::Sub(l, _) => l.clone(),
            Entry::Level(..) | Entry::Line => String::new(),
        };
        let widest = rows.iter().map(|e| g.text_width(&label(e), Font::Body, px)).fold(0.0, f64::max);
        let high: f64 = rows.iter().map(|e| if matches!(e, Entry::Line) { LINE } else { ROW }).sum();
        let least = if level == 0 && m.has_level() { 330.0 } else { 230.0 };
        let size = V2 { x: (widest + 84.0 * s).clamp(least * s, 460.0 * s), y: (high + 2.0 * PAD) * s };
        let mut r = spot(size, m.at, parent, &self.vp, s);
        if level == 0 {
            r.y += 8.0 * s * (1.0 - k);
        }
        let w = r.w;
        g.fill(&r.inset(-3.0 * s), 15.0 * s, a(t.bg, 0.35 * k));
        g.fill(&r, 12.0 * s, a(t.card, 0.98 * k));
        g.stroke(&r, 12.0 * s, 1.2 * s, a(t.accent, 0.45 * k));
        hits.push(Hit { rect: r, act: Action::MenuRow(level, usize::MAX), thing: None });
        g.push_clip(&r);
        let glyph = |g: &mut Gfx, ch: &str, x: f64, row: &R, c| {
            let px = 12.0 * s;
            g.text(ch, Font::Icon, px, x, row.center().y - px * 0.5, 30.0 * s, Align::Center, c);
        };
        let mut unfolded = None;
        let mut y = r.y + PAD * s;
        for (i, e) in rows.iter().enumerate() {
            if matches!(e, Entry::Line) {
                g.fill(&R::new(r.x + 14.0 * s, y + LINE * s / 2.0, w - 28.0 * s, s), 0.0, a(t.border, 0.7 * k));
                y += LINE * s;
                continue;
            }
            let rr = R::new(r.x + PAD * s, y, w - 2.0 * PAD * s, ROW * s);
            let open = m.path.get(level) == Some(&i);
            if open {
                unfolded = Some((r, rr));
            }
            if open || m.sel == Some((level, i)) {
                g.fill(&rr, 8.0 * s, a(t.accent, 0.16 * k));
            }
            if let &Entry::Level(now, muted) = e {
                self.draw_volume(g, &rr, now, muted, k, hits);
                y += ROW * s;
                continue;
            }
            let on = matches!(e, Entry::Item(_, true, _));
            if on {
                glyph(g, "\u{E73E}", rr.x + 17.0 * s, &rr, a(t.accent, k));
            }
            let ink = if on { t.accent } else { t.text };
            let ty = rr.center().y - px * 0.68;
            g.text(&label(e), Font::Body, px, rr.x + 34.0 * s, ty, w - 70.0 * s, Align::Left, a(ink, k));
            if matches!(e, Entry::Sub(..)) {
                glyph(g, "\u{E76C}", rr.right() - 16.0 * s, &rr, a(t.muted, k));
            }
            hits.push(Hit { rect: rr, act: Action::MenuRow(level, i), thing: None });
            y += ROW * s;
        }
        g.pop_clip();
        unfolded
    }

    /// Highlights the row under the cursor. True if that changed something.
    pub fn point_menu(&mut self, p: V2) -> bool {
        let row = match self.hit(p).map(|h| &h.act) {
            Some(&Action::MenuRow(level, i)) if i != usize::MAX => Some((level, i)),
            _ => None,
        };
        self.menu.point(row)
    }

    pub fn over_menu(&self, p: V2) -> bool {
        matches!(self.hit(p).map(|h| &h.act), Some(Action::MenuRow(..) | Action::Level | Action::Mute))
    }
}

const ROW: f64 = 34.0;
const LINE: f64 = 11.0;
const PAD: f64 = 6.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::menu::item;
    use orbit_core::Command;

    fn menu() -> Menu {
        let sub = |name: &str| Entry::Sub(name.into(), vec![item("Undo", Action::Run(Command::Undo))]);
        let mut m = Menu::default();
        m.open(V2::default(), true, vec![sub("Motion"), Entry::Line, item("Quit", Action::Run(Command::Quit)), sub("Theme")]);
        m
    }

    #[test]
    fn keyboard_skips_lines_and_wraps() {
        let mut m = menu();
        let mut seen = vec![];
        for _ in 0..4 {
            m.step(1);
            seen.push(m.sel.unwrap().1);
        }
        assert_eq!(seen, [0, 2, 3, 0]);
    }

    #[test]
    fn keyboard_goes_into_a_submenu_and_back() {
        let mut m = menu();
        m.step(1);
        assert_eq!(m.enter(), None);
        assert_eq!((m.sel, m.path.len()), (Some((1, 0)), 1));
        assert!(m.back());
        assert_eq!((m.sel, m.path.len()), (Some((0, 0)), 0));
        assert!(!m.back());
    }

    #[test]
    fn settings_stay_open_and_the_rest_closes() {
        let mut m = menu();
        assert_eq!(m.choose(0, 0), None);
        assert_eq!(m.choose(1, 0), Some(Action::Run(Command::Undo)));
        assert!(m.open);
        assert_eq!(m.choose(0, 2), Some(Action::Run(Command::Quit)));
        assert!(!m.open);
    }

    #[test]
    fn hovering_opens_a_submenu_and_crossing_a_row_keeps_it() {
        let mut m = menu();
        m.point(Some((0, 0)));
        m.tick(OPEN_AFTER + 0.01);
        assert_eq!(m.path, [0]);
        // Over another row on the way into the submenu.
        m.point(Some((0, 3)));
        m.tick(OPEN_AFTER + 0.01);
        m.point(Some((1, 0)));
        m.tick(1.0);
        assert_eq!(m.path, [0]);
        // Resting on the other row switches to its submenu.
        m.point(Some((0, 3)));
        m.tick(SWITCH_AFTER + 0.01);
        assert_eq!(m.path, [3]);
        m.point(Some((0, 2)));
        m.tick(SWITCH_AFTER + 0.01);
        assert!(m.path.is_empty());
    }

    #[test]
    fn a_submenu_opens_on_the_side_with_room() {
        let vp = R::new(0.0, 0.0, 1000.0, 800.0);
        let size = V2 { x: 250.0, y: 300.0 };
        let beside = |x: f64, y: f64| {
            let menu = R::new(x, 100.0, 250.0, 680.0);
            (menu, spot(size, V2::default(), Some((menu, R::new(x + 6.0, y, 238.0, 34.0))), &vp, 1.0))
        };
        let (menu, sub) = beside(100.0, 200.0);
        assert!(sub.x > menu.x + 200.0 && sub.y == 194.0);
        let (menu, sub) = beside(740.0, 700.0);
        assert!(sub.right() < menu.x + 10.0 && sub.bottom() <= 790.0);
    }
}
