//! From the text of the config file and a key to where every window goes: all of the window manager that needs no desktop.
//! With real windows and keys: `python -X utf8 plugins/orbit-wm/tests/live.py`.
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use orbit_wm::core::command::{Command, parse_line};
use orbit_wm::core::config::{Config, DEFAULT, MAIN_MODE};
use orbit_wm::core::geom::Rect;
use orbit_wm::core::keys;
use orbit_wm::core::model::{Arrival, Model};
use orbit_wm::core::monitors::Monitor;
use orbit_wm::core::plan::{Placed, Plan};
use orbit_wm::core::tree::Win;

/// A desktop that does what the plan says, with programs that may want more room than they are given.
struct Desk {
    config: Config,
    model: Model,
    mode: String,
    /// The least size of each window that is open.
    open: BTreeMap<Win, [i32; 2]>,
    next: Win,
}

fn screen(id: isize, x: i32, w: i32, h: i32, dpi: i32) -> Monitor {
    Monitor { id, full: Rect::new(x, 0, w, h), work: Rect::new(x, 24, w, h - 24), work_no_bar: None, dpi, shown: String::new() }
}

impl Desk {
    fn new(config: &str, screens: Vec<Monitor>) -> Self {
        let config = Config::parse(config);
        assert_eq!(config.problems, []);
        let mut model = Model::default();
        model.set_monitors(screens);
        model.configure(&config);
        Self { config, model, mode: MAIN_MODE.into(), open: BTreeMap::new(), next: 1 }
    }

    fn usual() -> Self {
        Self::new(DEFAULT, vec![screen(1, 0, 2560, 1440, 96)])
    }

    fn opens(&mut self, least: [i32; 2]) -> Win {
        let win = self.next;
        self.next += 1;
        self.open.insert(win, least);
        self.model.add(Arrival { win, rect: Rect::new(100, 100, 800, 600), ..Arrival::default() });
        self.settle();
        win
    }

    fn closes(&mut self, win: Win) {
        self.open.remove(&win);
        self.model.remove(win);
        self.settle();
    }

    /// Programs take the place they are given, or their least size, and the model learns of that.
    fn settle(&mut self) {
        for _ in 0..4 {
            let mut news = false;
            for p in self.model.plan().show.iter().filter(|p| !p.floating) {
                let (told, least) = ([p.rect.w, p.rect.h], self.open[&p.win]);
                news |= self.model.learn(p.win, told, [told[0].max(least[0]), told[1].max(least[1])], 4);
            }
            if !news {
                return;
            }
        }
    }

    /// Presses a shortcut as the config file writes it. False if it has none.
    fn press(&mut self, combo: &str) -> bool {
        let (mods, vk) = keys::parse(combo).unwrap();
        let Some(bind) = self.config.binds.iter().find(|b| (b.mods, b.vk) == (mods, vk) && b.mode == self.mode) else { return false };
        for c in bind.run.clone() {
            self.run(&c);
        }
        self.settle();
        true
    }

    fn run(&mut self, c: &Command) {
        match c {
            Command::Mode(m) => self.mode = m.clone(),
            Command::Kill => {
                if let Some(w) = self.model.focused_window() {
                    self.closes(w);
                }
            }
            c => _ = self.model.run(c),
        }
    }

    fn msg(&mut self, line: &str) {
        for c in parse_line(line).unwrap() {
            self.run(&c);
        }
        self.settle();
    }

    fn rect(&self, win: Win) -> Rect {
        self.model.plan().show.iter().find(|p| p.win == win).unwrap_or_else(|| panic!("{win} is not shown")).rect
    }

    fn shown(&self) -> Vec<Win> {
        let mut v: Vec<Win> = self.model.plan().show.iter().map(|p| p.win).collect();
        v.sort_unstable();
        v
    }

    /// What must be true at any time, whatever was pressed.
    fn check(&self, after: &str) {
        let plan = self.model.plan();
        let known: HashSet<Win> = self.open.keys().copied().collect();
        let (show, hide): (Vec<Win>, Vec<Win>) = (plan.show.iter().map(|p| p.win).collect(), plan.hide.clone());
        let all: HashSet<Win> = show.iter().chain(&hide).copied().collect();
        assert_eq!(all, known, "after {after}: every window is either shown or hidden");
        assert_eq!(show.len() + hide.len(), known.len(), "after {after}: and none is both, or twice");
        assert!(plan.focus.is_none_or(|w| show.contains(&w)), "after {after}: {:?} has the focus, but is hidden", plan.focus);
        assert!(plan.later.iter().all(|p| hide.contains(&p.win)), "after {after}: placed ahead although shown");
        self.no_overlap(&plan, after);
    }

    fn no_overlap(&self, plan: &Plan, after: &str) {
        let full = |p: &Placed| self.model.monitors.iter().any(|m| m.full == p.rect);
        if plan.show.iter().any(full) {
            return; // that one lies over the others
        }
        // windows that need more than there is may lie over others, and only those
        let roomy = |w: Win| self.open[&w] == [0, 0];
        let tiles: Vec<(Rect, bool)> = plan.show.iter().filter(|p| !p.floating).map(|p| (p.rect.inset(-p.border.0), roomy(p.win))).collect();
        let icons = plan.icons.iter().map(|i| (i.rect, true));
        let strips = plan.strips.iter().map(|s| (s.rect, true));
        let all: Vec<(Rect, bool)> = tiles.into_iter().chain(icons).chain(strips).collect();
        for (i, (a, _)) in all.iter().enumerate() {
            assert!(a.w > 0 && a.h > 0, "after {after}: {a:?} is empty");
            assert!(self.model.monitors.iter().any(|m| m.work.covers(a)), "after {after}: {a:?} is not on a screen");
            for (b, _) in all[..i].iter().filter(|_| all.iter().all(|r| r.1)) {
                let apart = a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
                assert!(apart, "after {after}: {a:?} lies over {b:?}");
            }
        }
    }
}

/// The same row of numbers every time, so that a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}

#[test]
fn the_usual_config_has_every_shortcut_once() {
    let c = Config::parse(DEFAULT);
    assert_eq!(c.problems, []);
    let mut seen = HashSet::new();
    assert!(c.binds.iter().all(|b| seen.insert((&b.mode, b.mods, b.vk))));
    // a mode that nothing leads out of would swallow the keys for good
    for mode in c.binds.iter().map(|b| &b.mode).filter(|m| *m != MAIN_MODE) {
        let out = |b: &&orbit_wm::core::config::Bind| b.mode == *mode && b.run.contains(&Command::Mode(MAIN_MODE.into()));
        assert!(c.binds.iter().any(|b| out(&b)), "no way out of {mode}");
    }
}

#[test]
fn a_spiral_fills_the_screen() {
    let mut d = Desk::usual();
    let w: Vec<Win> = (0..4).map(|_| d.opens([0, 0])).collect();
    d.check("four windows");
    let r: Vec<Rect> = w.iter().map(|&w| d.rect(w)).collect();
    assert!(r[1].x > r[0].right() && r[2].y > r[1].bottom() && r[3].x > r[2].right(), "{r:?}");
    // 8 pixels between them, and a border of 3 around each; only that is left free
    assert_eq!((r[0].x, r[1].x - r[0].right(), r[2].y - r[1].bottom()), (8 + 3, 8 + 6, 8 + 6));
    d.closes(w[3]);
    assert_eq!(d.rect(w[2]).right(), r[1].right());
}

#[test]
fn keys_go_all_the_way() {
    let mut d = Desk::usual();
    let (a, b) = (d.opens([0, 0]), d.opens([0, 0]));
    let was = (d.rect(a), d.rect(b));
    d.press("Mod4+Left");
    assert_eq!(d.model.focused_window(), Some(a));
    d.press("Mod4+Shift+Right");
    assert_eq!((d.rect(b), d.rect(a)), was);
    d.press("Mod4+3");
    assert_eq!((d.shown(), d.model.focused_window()), (vec![], None));
    let c = d.opens([0, 0]);
    d.press("Mod4+1");
    assert_eq!((d.shown(), d.model.space_of(c)), (vec![a, b], Some("3")));
    d.press("Mod4+Shift+3");
    d.press("Mod4+3");
    assert_eq!(d.shown(), [a, c]);
    // a mode changes what keys mean, and only until it ends
    let w = d.rect(a).w;
    assert!(d.press("Mod4+z") && d.press("Left") && !d.press("Mod4+1") && d.press("Escape") && !d.press("Left"));
    assert_ne!(d.rect(a).w, w);
    d.press("Mod4+Shift+q");
    assert_eq!(d.shown(), [c]);
    d.check("closing");
}

#[test]
fn windows_without_room_become_icons_and_come_back() {
    let mut d = Desk::usual();
    let w: Vec<Win> = (0..6).map(|_| d.opens([900, 600])).collect();
    d.check("six that need much room");
    assert!(d.shown().contains(&w[5]), "the new one is seen");
    for _ in 0..5 {
        d.press("Mod4+Ctrl+Down");
    }
    d.check("zooming out");
    let plan = d.model.plan();
    let small: Vec<Win> = plan.icons.iter().flat_map(|i| &i.wins).map(|i| i.0).collect();
    assert!(!small.is_empty() && small.iter().all(|w| plan.hide.contains(w)));
    for _ in 0..5 {
        d.press("Mod4+Ctrl+Up");
        d.check("zooming in");
    }
    w[1..].iter().for_each(|&w| d.closes(w));
    assert!(d.model.plan().icons.is_empty() && d.rect(w[0]).w > 2500);
}

#[test]
fn a_game_has_the_screen_to_itself() {
    let mut d = Desk::new(&format!("{DEFAULT}\nbindsym Mod4+Shift+g games show"), vec![screen(1, 0, 2560, 1440, 96)]);
    let a = d.opens([0, 0]);
    let full = d.model.monitors[0].full;
    let game = d.next;
    d.next += 1;
    d.open.insert(game, [0, 0]);
    d.model.add(Arrival { win: game, rect: full, whole: true, ..Arrival::default() });
    assert_eq!((d.shown(), d.model.plan().hide.contains(&game)), (vec![a], true));
    for back in ["Mod4+Shift+g", "Mod4+1", "Mod4+Next", "Mod4+Prior"] {
        d.press("Mod4+Shift+g");
        assert_eq!((d.shown(), d.model.focused_window()), (vec![game], Some(game)), "{back}");
        // whatever opens meanwhile does so elsewhere, and nothing moves the game
        let new = d.opens([0, 0]);
        d.press("Mod4+Shift+Left");
        d.press("Mod4+f");
        d.press("Mod4+backslash");
        assert_eq!((d.shown(), d.model.space_of(new)), (vec![game], Some("1")), "{back}");
        d.press(back);
        assert!(d.shown().contains(&new) && !d.shown().contains(&game), "{back}");
        d.closes(new);
        d.check(back);
    }
    d.model.focused(game); // Alt+Tab
    d.closes(game);
    assert_eq!((d.shown(), d.model.here()), (vec![a], "1"));
    d.check("the game is over");
}

#[test]
fn a_game_on_a_workspace_like_others_is_never_moved() {
    let mut d = Desk::new(&format!("{DEFAULT}\ngame_workspace no"), vec![screen(1, 0, 2560, 1440, 96)]);
    let a = d.opens([0, 0]);
    let full = d.model.monitors[0].full;
    let game = d.next;
    d.next += 1;
    d.open.insert(game, [0, 0]);
    d.model.add(Arrival { win: game, rect: full, whole: true, ..Arrival::default() });
    let seen = |d: &Desk| d.model.plan().show.iter().find(|p| p.win == game).map(|p| (p.rect, p.border.0, p.whole));
    assert_eq!((d.model.focused_window(), seen(&d)), (Some(game), Some((full, 0, true))));
    assert!(d.rect(a).w > 2500, "it takes no room from the tiles");
    for key in ["Mod4+Shift+Left", "Mod4+f", "Mod4+Shift+space", "Mod4+h"] {
        d.press(key);
        assert_eq!(seen(&d), Some((full, 0, true)), "{key}");
    }
    d.press("Mod4+2");
    assert_eq!((d.shown(), d.model.plan().hide.contains(&game)), (vec![], true));
    d.press("Mod4+1");
    assert_eq!((d.shown(), d.model.focused_window()), (vec![a, game], Some(game)));
    // back to the tiles, where the wheel finds the window under the pointer although the game fills the screen behind it
    d.press("Mod4+Left");
    assert_eq!((d.model.focused_window(), d.model.under((900, 700))), (Some(a), Some(a)));
    d.model.focused(game);
    assert_eq!(d.model.under((900, 700)), None);
    d.press("Mod4+Shift+3");
    assert_eq!((d.shown(), d.model.space_of(game)), (vec![a], Some("3")));
    d.check("sending it away");
}

#[test]
fn a_screen_that_goes_leaves_no_window_behind() {
    let two = || vec![screen(1, 0, 2560, 1440, 96), screen(2, 2560, 1920, 1080, 144)];
    let mut d = Desk::new(DEFAULT, two());
    d.opens([0, 0]);
    d.msg("workspace 2; workspace 1");
    d.press("Mod4+2");
    d.opens([0, 0]);
    d.opens([0, 0]);
    d.check("two screens");
    d.model.set_monitors(vec![]); // as while the PC sleeps
    d.check("no screen at all");
    d.model.set_monitors(two().split_off(1));
    d.check("one is gone");
    for n in 1..=3 {
        d.press(&format!("Mod4+{n}"));
        d.check("looking at each workspace");
    }
    d.model.set_monitors(two());
    d.check("it is back");
    assert_eq!(d.model.known().len(), 3);
}

/// Thousands of shortcuts in any order, with windows that open and close meanwhile.
#[test]
fn nothing_gets_lost_whatever_is_pressed() {
    for seed in 0..12 {
        let mut dice = Dice(seed);
        let screens = if seed % 3 == 0 { vec![screen(1, 0, 1920, 1080, 96), screen(2, 1920, 1280, 1024, 120)] } else { vec![screen(1, 0, 2560, 1440, 96)] };
        // some windows need room in every fourth round only: the check for overlaps is strict without them
        let least = if seed % 4 == 1 { [500, 300] } else { [0, 0] };
        let mut d = Desk::new(DEFAULT, screens);
        let mut before = vec![];
        for step in 0..700 {
            let what = match dice.roll(10) {
                0 | 1 if d.open.len() < 9 => format!("open {}", d.opens(least)),
                2 if !d.open.is_empty() => {
                    let w = *d.open.keys().nth(dice.roll(d.open.len())).unwrap();
                    d.closes(w);
                    format!("close {w}")
                }
                3 if !d.open.is_empty() => {
                    let w = *d.open.keys().nth(dice.roll(d.open.len())).unwrap();
                    d.model.focused(w); // as with Alt+Tab or a click
                    d.settle();
                    format!("focus {w}")
                }
                _ => {
                    let binds: Vec<_> = d.config.binds.iter().filter(|b| b.mode == d.mode).cloned().collect();
                    let b = &binds[dice.roll(binds.len())];
                    b.run.iter().for_each(|c| d.run(c));
                    d.settle();
                    format!("{:?}", b.run)
                }
            };
            before.push(what);
            let last = before[before.len().saturating_sub(6)..].join(" | ");
            d.check(&format!("seed {seed}, step {step}: {last}"));
        }
        // everything can be brought back from wherever it went
        d.msg("mode default; zoom off");
        for w in d.model.known() {
            d.model.focused(w);
            d.settle();
            assert!(d.shown().contains(&w), "seed {seed}: {w} cannot be reached");
        }
    }
}

#[test]
fn many_windows_and_deep_splits_take_no_time() {
    let began = Instant::now();
    let mut d = Desk::usual();
    (0..60).for_each(|_| _ = d.opens([120, 80]));
    d.check("sixty windows");
    // the main thread of a program has 1 MB of stack: with little of it, splits without end would show at once
    let deep = || {
        let mut d = Desk::usual();
        d.opens([0, 0]);
        for _ in 0..3000 {
            d.msg("layout tabbed; split v");
        }
        d.opens([0, 0]);
        d.check("splits in splits");
    };
    std::thread::Builder::new().stack_size(512 << 10).spawn(deep).unwrap().join().unwrap();
    assert!(began.elapsed() < Duration::from_secs(20), "{:?}", began.elapsed());
}

#[test]
fn senseless_numbers_do_no_harm() {
    let mut d = Desk::usual();
    d.opens([0, 0]);
    let w = d.opens([0, 0]);
    for n in ["2147483647", "-2147483648", "99999", "0", "-5"] {
        for line in ["gaps inner plus", "gaps outer set", "gaps inner minus", "move right", "resize grow width", "resize shrink height", "resize shrink left"] {
            for how in ["floating enable", "floating disable"] {
                d.msg(how);
                (0..50).for_each(|_| d.msg(&format!("{line} {n}")));
                assert!(d.model.known().contains(&w) && d.model.plan().show.iter().all(|p| p.rect.w > 0 && p.rect.h > 0), "{how}; {line} {n}");
            }
        }
    }
}
