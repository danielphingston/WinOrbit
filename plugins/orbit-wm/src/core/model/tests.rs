use super::*;
use crate::core::command::parse_line;
use crate::core::geom::Dir;

fn desk(config: &str) -> Model {
    let mut m = Model::default();
    // most of these are about rows, as i3 has them
    m.configure(&Config::parse(&format!("auto_split no\n{config}")));
    m.set_monitors(vec![screen(1, 0)]);
    m
}

fn screen(id: isize, x: i32) -> Monitor {
    let (full, work) = (Rect::new(x, 0, 1000, 800), Rect::new(x, 24, 1000, 776));
    Monitor { id, full, work, work_no_bar: None, dpi: 96, shown: String::new() }
}

fn open(m: &mut Model, wins: std::ops::RangeInclusive<isize>) {
    for win in wins {
        m.add(Arrival { win, rect: Rect::new(10, 10, 300, 200), ..Arrival::default() });
    }
}

fn run(m: &mut Model, line: &str) {
    for c in parse_line(line).unwrap() {
        assert!(m.run(&c), "{line}");
    }
}

fn rect(m: &Model, win: Win) -> Rect {
    m.plan().show.iter().find(|p| p.win == win).unwrap().rect
}

#[test]
fn workspaces_hide_and_show_their_windows() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    run(&mut m, "workspace 2");
    assert_eq!((m.plan().hide.len(), m.plan().show.len(), m.focused_window()), (2, 0, None));
    open(&mut m, 3..=3);
    assert_eq!(m.space_of(3), Some("2"));
    run(&mut m, "workspace 1");
    assert_eq!((m.plan().hide, m.focused_window()), (vec![3], Some(2)));
    // Alt+Tab to a window of another workspace goes there
    m.focused(3);
    assert_eq!((m.here(), m.visible(1), m.visible(3)), ("2", false, true));
}

#[test]
fn an_empty_workspace_is_gone_once_left() {
    let mut m = desk("");
    open(&mut m, 1..=1);
    run(&mut m, "workspace 10; workspace 2; workspace 1");
    assert_eq!(m.overview(), [("1", 1)]);
    run(&mut m, "workspace 10");
    open(&mut m, 2..=2);
    run(&mut m, "workspace 2");
    open(&mut m, 3..=3);
    assert_eq!(m.overview(), [("1", 1), ("2", 1), ("10", 1)]);
    run(&mut m, "workspace next");
    assert_eq!(m.here(), "10");
    run(&mut m, "workspace next");
    assert_eq!(m.here(), "1");
    run(&mut m, "workspace back_and_forth");
    assert_eq!(m.here(), "10");
}

#[test]
fn a_window_is_sent_away_and_the_view_stays() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    run(&mut m, "move container to workspace 3");
    assert_eq!((m.here(), m.plan().hide, m.focused_window()), ("1", vec![2], Some(1)));
    m.remove(2);
    assert_eq!(m.overview(), [("1", 1)]);
}

#[test]
fn gaps_and_borders_take_their_space() {
    let mut m = desk("gaps inner 10\ngaps outer 5\ndefault_border pixel 3\nclient.focused #ff0000\nclient.unfocused #00ff00");
    open(&mut m, 1..=2);
    // 15 to the edge, 10 between, and 3 inside each for the border
    assert_eq!(rect(&m, 1), Rect::new(18, 42, 474, 740));
    assert_eq!(rect(&m, 2), Rect::new(508, 42, 474, 740));
    let borders: Vec<_> = m.plan().show.iter().map(|p| p.border).collect();
    assert_eq!(borders, [(3, 0x00ff00), (3, 0xff0000)]);
    run(&mut m, "gaps inner all set 0; gaps outer all minus 5");
    assert_eq!(rect(&m, 1), Rect::new(3, 27, 494, 770));
    run(&mut m, "gaps inner all toggle 1");
    assert_eq!(m.look.inner, 10);
}

#[test]
fn smart_gaps_leave_a_single_window_alone() {
    let mut m = desk("gaps inner 10\ndefault_border pixel 3\nsmart_gaps on\nsmart_borders on");
    open(&mut m, 1..=1);
    assert_eq!(rect(&m, 1), Rect::new(0, 24, 1000, 776));
    open(&mut m, 2..=2);
    assert_ne!(rect(&m, 1).x, 0);
}

#[test]
fn floating_and_fullscreen_come_and_go() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    run(&mut m, "floating toggle");
    assert!(m.floats(2) && rect(&m, 1).w > 900);
    assert_eq!(rect(&m, 2), Rect::new(350, 312, 300, 200));
    run(&mut m, "move left 50 px; resize grow width 20 px");
    assert_eq!(rect(&m, 2), Rect::new(300, 312, 320, 200));
    run(&mut m, "focus mode_toggle");
    assert_eq!(m.focused_window(), Some(1));
    run(&mut m, "fullscreen");
    assert_eq!(rect(&m, 1), Rect::new(0, 0, 1000, 800));
    run(&mut m, "fullscreen");
    run(&mut m, "focus mode_toggle; floating disable");
    assert_eq!((m.floats(2), rect(&m, 1).w), (false, rect(&m, 2).w));
}

#[test]
fn rules_place_new_windows() {
    let mut m = desk("assign [exe=\"discord\"] 9\nfor_window [class=\"^Calc$\"] floating enable");
    let about = |class: &str, exe: &str| About { class: class.into(), exe: exe.into(), title: "t".into() };
    m.add(Arrival { win: 1, about: about("x", "Discord.exe"), ..Arrival::default() });
    m.add(Arrival { win: 2, about: about("Calc", "c.exe"), rect: Rect::new(0, 0, 100, 100), ..Arrival::default() });
    m.add(Arrival { win: 3, owner: 1, floating: true, ..Arrival::default() });
    assert_eq!((m.space_of(1), m.floats(2), m.space_of(3)), (Some("9"), true, Some("9")));
}

fn comes(m: &mut Model, win: Win, exe: &str, came: Came) -> String {
    let about = About { exe: exe.into(), title: "t".into(), ..About::default() };
    m.add(Arrival { win, about, came, ..Arrival::default() });
    m.space_of(win).unwrap().to_string()
}

#[test]
fn new_programs_open_on_the_default_workspace() {
    let mut m = desk("default_workspace 5\nassign [exe=\"discord\"] 9");
    assert_eq!(comes(&mut m, 1, "a.exe", Came::Before), "1");
    assert_eq!(comes(&mut m, 2, "b.exe", Came::New), "5");
    assert_eq!(comes(&mut m, 3, "A.EXE", Came::New), "1", "a second window of a program opens in sight");
    assert_eq!(comes(&mut m, 4, "Discord.exe", Came::New), "9", "a pin counts for more");
    assert_eq!(comes(&mut m, 5, "c.exe", Came::Back), "1");
    m.add(Arrival { win: 6, about: About { exe: "e.exe".into(), ..About::default() }, came: Came::New, owner: 4, ..Arrival::default() });
    assert_eq!(m.space_of(6), Some("9"), "a dialog opens with its window");
    m.configure(&Config::parse(""));
    assert_eq!(comes(&mut m, 7, "d.exe", Came::New), "1");
}

#[test]
fn programs_open_where_they_were_last() {
    let mut m = desk("remember_workspace [exe=\"^zen\"]\ndefault_workspace 5\nassign [exe=\"discord\"] 9");
    assert_eq!(comes(&mut m, 1, "zen.exe", Came::New), "5", "never seen before");
    m.run_on(1, &Command::MoveTo(Where::Name("3".into())));
    m.remove(1);
    assert_eq!(comes(&mut m, 1, "Zen.exe", Came::New), "3");
    // the one that closes last counts, and the scratchpad does not
    assert_eq!(comes(&mut m, 2, "zen.exe", Came::New), "1");
    m.remove(2);
    m.remove(1);
    assert_eq!(m.notes(), "zen.exe\t3\n", "others are not written down");
    comes(&mut m, 1, "zen.exe", Came::New);
    m.run_on(1, &Command::Stash);
    m.remove(1);
    // also after a new start, for those that are open by then
    let mut n = desk("remember_workspace yes\nassign [exe=\"discord\"] 9");
    n.read_notes(&(m.notes() + "discord.exe\t4\nbad\nx\t__i3_scratch\n"));
    assert_eq!((comes(&mut n, 1, "zen.exe", Came::Before), comes(&mut n, 2, "discord.exe", Came::New)), ("3".into(), "9".into()));
    assert_eq!(n.notes(), "discord.exe\t9\nzen.exe\t3\n");
    comes(&mut n, 3, "late.exe", Came::New);
    n.last.clear();
    n.configure(&Config::parse("remember_workspace [exe=\"late\"]"));
    assert_eq!(n.notes(), "late.exe\t1\n", "turned on while it is open");
    n.remove(1);
    n.configure(&Config::parse("remember_workspace no"));
    assert_eq!(comes(&mut n, 1, "zen.exe", Came::New), "1");
}

fn game(m: &mut Model, win: Win, exe: &str) {
    m.add(Arrival { win, about: About { exe: exe.into(), ..About::default() }, whole: true, came: Came::New, monitor: Some(1), ..Arrival::default() });
}

#[test]
fn a_game_has_a_workspace_to_itself() {
    let mut m = desk("remember_workspace yes");
    open(&mut m, 1..=1);
    game(&mut m, 2, "g.exe");
    assert!(!m.visible(2) && m.here() == "1", "nobody has gone there yet");
    m.focused(2);
    assert!(m.playing() && m.visible(2) && !m.visible(1));
    assert_eq!(m.overview(), [("1", 1)]);
    // nothing else gets in: not by opening, sending or the scratchpad
    assert_eq!(comes(&mut m, 3, "a.exe", Came::New), "1");
    assert_eq!(comes(&mut m, 4, "b.exe", Came::Back), "1");
    run(&mut m, "mark x");
    m.run_on(3, &Command::MoveToMark("x".into()));
    m.run_on(4, &Command::Stash);
    assert_eq!((m.space_of(3), m.playing()), (Some("1"), true));
    run(&mut m, "scratchpad show");
    assert!(!m.playing() && m.visible(4) && m.here() == "1");
    // but what belongs to it does
    m.add(Arrival { win: 5, owner: 2, floating: true, ..Arrival::default() });
    assert_eq!(m.space_of(5), m.space_of(2));
    m.remove(5);
    // there and back, and out of it by turns and by number
    for (out, to) in [("games show", "1"), ("workspace next", "1"), ("workspace prev", "1"), ("workspace 7", "7"), ("workspace back_and_forth", "7")] {
        run(&mut m, "games show");
        assert!(m.playing(), "{out}");
        run(&mut m, out);
        assert_eq!(m.here(), to, "{out}");
    }
    // a second one has its own
    game(&mut m, 6, "h.exe");
    assert_ne!(m.space_of(6), m.space_of(2));
    let label = |m: &Model, w| m.label(m.space_of(w).unwrap());
    assert_eq!((label(&m, 2), label(&m, 6), label(&m, 3)), ("Game".into(), "Game 2".into(), "1".into()));
    run(&mut m, "games show");
    assert!(m.visible(2) && !m.visible(6));
    run(&mut m, "games show");
    assert!(m.visible(6) && !m.visible(2));
    // over: back to where one was, and it is not remembered as a place
    m.remove(6);
    assert_eq!((m.here(), m.playing(), m.notes().contains("__"), m.notes().contains("h.exe")), ("7", false, false, false));
    m.remove(2);
    run(&mut m, "games show");
    assert_eq!((m.here(), m.has_games()), ("7", false));
}

#[test]
fn a_game_can_be_on_a_workspace_like_all_others() {
    let mut m = desk("game_workspace no");
    game(&mut m, 1, "g.exe");
    assert_eq!((m.space_of(1), m.visible(1)), (Some("1"), true));
    // a pin counts for more, and one that was moved stays there
    let mut m = desk("assign [exe=\"^g\"] 5");
    game(&mut m, 1, "g.exe");
    assert_eq!(m.space_of(1), Some("5"));
    let mut m = desk("");
    game(&mut m, 1, "g.exe");
    m.focused(1);
    run(&mut m, "move container to workspace 3");
    assert_eq!((m.space_of(1), m.here(), m.playing()), (Some("3"), "1", false));
    m.restage(1);
    assert!(m.playing() && m.visible(1) && m.overview().is_empty());
    // on the second screen, with the game over while that screen shows it
    let mut m = desk("");
    m.set_monitors(vec![screen(1, 0), screen(2, 1000)]);
    let there = m.monitors[1].shown.clone();
    m.add(Arrival { win: 1, whole: true, monitor: Some(2), ..Arrival::default() });
    m.focused(1);
    assert!(m.at == 1 && m.monitors[0].shown == "1");
    m.set_monitors(vec![screen(1, 0)]);
    assert!(m.knows(1));
    m.set_monitors(vec![screen(1, 0), screen(2, 1000)]);
    m.focused(1);
    m.remove(1);
    assert!(m.monitors.iter().all(|s| !of_a_game(&s.shown)) && m.monitors[0].shown != m.monitors[1].shown, "{there}");
}

#[test]
fn what_is_chosen_later_counts_for_more() {
    let conf = "assign [exe=\"^a\"] 4\nremember_workspace yes\nassign [exe=\"^a\"] current\nremember_workspace [exe=\"^b\"] no\nassign [exe=\"^c\"] 2\nassign [exe=\"^c\"] 3";
    let mut m = desk(conf);
    let home = |m: &Model, exe: &str| m.home(&About { exe: exe.into(), ..About::default() });
    assert_eq!((home(&m, "a.exe"), home(&m, "b.exe"), home(&m, "c.exe")), (Home::Last, Home::Here, Home::At("3".into())));
    assert_eq!((comes(&mut m, 1, "a.exe", Came::New), comes(&mut m, 2, "c.exe", Came::New)), ("1".into(), "3".into()));
}

#[test]
fn the_mouse_swaps_and_resizes_tiles() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    let (a, b) = (rect(&m, 1), rect(&m, 2));
    m.dropped(1, a, Rect::new(a.x + 500, a.y, a.w, a.h), (900, 300));
    assert_eq!((rect(&m, 1), rect(&m, 2)), (b, a));
    m.dropped(2, a, Rect::new(a.x, a.y, a.w + 100, a.h), (0, 0));
    assert!((rect(&m, 2).w - a.w - 100).abs() <= 1 && (rect(&m, 1).w - a.w + 100).abs() <= 1);
}

#[test]
fn a_second_screen_has_its_own_workspace_and_gives_it_back() {
    let mut m = desk("");
    open(&mut m, 1..=1);
    m.set_monitors(vec![screen(1, 0), screen(2, 1000)]);
    run(&mut m, "focus right");
    assert_eq!(m.here(), "2");
    open(&mut m, 2..=2);
    assert!(rect(&m, 2).x >= 1000 && m.visible(1));
    run(&mut m, "move left");
    assert_eq!((m.space_of(2), m.here()), (Some("1"), "1"));
    run(&mut m, "move container to workspace 2");
    m.set_monitors(vec![screen(1, 0)]);
    assert_eq!((m.here(), m.overview().len()), ("1", 2));
    assert!(!m.visible(2) && m.known().len() == 2);
}

#[test]
fn no_window_is_lost_whatever_is_pressed() {
    let lines = [
        "focus left", "focus down", "move up", "move right", "move left", "split v", "split h", "layout toggle", "workspace 1",
        "workspace 2", "workspace 3", "workspace prev", "move container to workspace 2", "move container to workspace 1",
        "floating toggle", "fullscreen", "focus parent", "focus mode_toggle", "resize grow width 10 px", "resize shrink height 30 px",
        "zoom in", "zoom in", "zoom out", "title_bars toggle", "layout tabbed", "layout stacking", "layout toggle all",
        "move scratchpad", "scratchpad show", "scratchpad show", "floating disable",
        "mark a", "mark --add b", "mark --toggle a", "[con_mark=\"a\"] focus", "move container to mark b", "swap container with mark a",
        "[con_mark=\"^b$\"] scratchpad show", "[con_mark=\"a\"] move scratchpad",
    ];
    let mut m = desk("gaps inner 4\ndefault_border pixel 2");
    let (mut seed, mut next, mut open) = (3u64, 1, vec![]);
    for _ in 0..20_000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let n = (seed >> 33) as usize;
        if n.is_multiple_of(9) && open.len() < 8 {
            m.add(Arrival { win: next, rect: Rect::new(0, 0, 200, 200), ..Arrival::default() });
            open.push(next);
            next += 1;
        } else if n.is_multiple_of(23) && !open.is_empty() {
            m.remove(open.swap_remove(n / 23 % open.len()));
        } else {
            run(&mut m, lines[n % lines.len()]);
        }
        let p = m.plan();
        let mut all: Vec<Win> = p.show.iter().map(|p| p.win).chain(p.hide.iter().copied()).collect();
        all.sort();
        open.sort();
        assert_eq!(all, open);
        assert!(p.focus.is_none_or(|f| p.show.iter().any(|p| p.win == f)));
        let empty_view = p.show.is_empty();
        assert_eq!(p.focus.is_none(), empty_view);
    }
    assert!(!m.screen_beside(Dir::Left).is_some());
}

#[test]
fn zoomed_away_windows_are_hidden_and_come_back() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    assert_eq!(m.under((100, 100)), Some(1));
    run(&mut m, "zoom in");
    assert_eq!((m.plan().hide, m.visible(1), m.under((100, 100))), (vec![1], false, Some(2)));
    m.focused(1); // Alt+Tab
    assert!(m.plan().hide.is_empty());
    run(&mut m, "zoom in; fullscreen toggle; zoom out");
    assert_eq!((m.full(1), m.plan().hide), (false, vec![2]));
    run(&mut m, "zoom off");
    assert!(m.visible(2));
}

#[test]
fn tabs_behind_are_hidden_until_they_are_picked() {
    let mut m = desk("default_border pixel 3");
    open(&mut m, 1..=2);
    run(&mut m, "layout tabbed");
    let p = m.plan();
    assert_eq!((p.hide, p.strips[0].rect, rect(&m, 2)), (vec![1], Rect::new(0, 24, 1000, 24), Rect::new(3, 51, 994, 746)));
    m.focused(1); // a click on its title
    assert_eq!((m.plan().hide, m.visible(1)), (vec![2], true));
    run(&mut m, "fullscreen toggle");
    assert!(m.plan().strips.is_empty());
}

#[test]
fn the_scratchpad_puts_windows_aside_and_brings_them_anywhere() {
    let mut m = desk("");
    open(&mut m, 1..=3);
    run(&mut m, "move scratchpad; move scratchpad");
    assert_eq!((m.plan().show.len(), m.plan().hide.len(), m.focused_window()), (1, 2, Some(1)));
    // half as wide and three quarters as high as the screen, in the middle
    run(&mut m, "workspace 5; scratchpad show");
    assert_eq!((m.focused_window(), rect(&m, 3), m.floats(3)), (Some(3), Rect::new(250, 121, 500, 582), true));
    // one after the other
    run(&mut m, "scratchpad show");
    assert!(m.focused_window().is_none());
    run(&mut m, "scratchpad show");
    assert_eq!(m.focused_window(), Some(2));
    // left behind on another workspace, it comes along; it is not one that next and prev go to
    run(&mut m, "workspace 1; scratchpad show");
    assert_eq!((m.space_of(2), m.focused_window(), m.overview()), (Some("1"), Some(2), vec![("1", 2)]));
    run(&mut m, "focus mode_toggle; scratchpad show");
    assert_eq!(m.focused_window(), Some(2), "seen but without the focus: only gets that");
    // tiled again, it is a window like any other
    run(&mut m, "floating disable; scratchpad show");
    assert_eq!((m.floats(2), m.focused_window(), m.known().len()), (false, Some(3), 3));
    run(&mut m, "scratchpad show");
    m.focused(3); // picked on the map
    assert_eq!((m.space_of(3), m.visible(3)), (Some("1"), true));
}

#[test]
fn marks_find_windows_wherever_they_are() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    run(&mut m, "mark a; workspace 2");
    open(&mut m, 3..=4);
    run(&mut m, "mark --add b; mark --add c");
    assert_eq!((m.marks(2), m.marks(4).len()), (&["a".to_string()][..], 2));
    run(&mut m, "[con_mark=\"^a$\"] focus");
    assert_eq!((m.here(), m.focused_window()), ("1", Some(2)));
    // a mark is on one window only, and without --add it replaces the others
    run(&mut m, "mark b");
    assert_eq!((m.marks(2).join(" "), m.marks(4).join(" ")), ("b".into(), "c".into()));
    run(&mut m, "mark --toggle b; unmark");
    assert!([2, 4].iter().all(|&w| m.marks(w).is_empty()));
}

#[test]
fn windows_go_to_a_mark_or_trade_places_with_it() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    m.focused(1);
    run(&mut m, "mark a; workspace 2");
    open(&mut m, 3..=4);
    run(&mut m, "move window to mark a");
    assert_eq!((m.space_of(4), m.here(), m.spaces["1"].tree.windows()), (Some("1"), "2", vec![1, 4, 2]));
    run(&mut m, "swap container with mark a");
    assert_eq!((m.space_of(1), m.space_of(3), m.focused_window()), (Some("2"), Some("1"), Some(1)));
    // with a floating one: each takes over what the other was
    run(&mut m, "workspace 1; floating enable; swap container with mark a");
    assert_eq!((m.space_of(1), m.floats(1), m.here()), (Some("1"), true, "1"));
    // on the same workspace the focus stays with the window
    run(&mut m, "floating disable; focus left; swap container with mark a");
    let w = m.focused_window().unwrap();
    assert!(w != 1 && m.space_of(w) == Some("1"));
}

#[test]
fn brackets_choose_windows_by_what_they_are() {
    let mut m = desk("for_window [class=\"^x$\"] mark --add x");
    for win in 1..=3 {
        let class = if win < 3 { "y" } else { "x" };
        m.add(Arrival { win, about: About { class: class.into(), title: "t".into(), ..About::default() }, ..Arrival::default() });
    }
    assert_eq!(m.marks(3), ["x"]);
    run(&mut m, "[class=\"y\"] move container to workspace 7");
    assert_eq!(m.overview(), [("1", 1), ("7", 2)]);
    m.retitle(2, "news".into());
    run(&mut m, "[title=\"news\"] move scratchpad; [title=\"news\"] scratchpad show");
    assert_eq!((m.space_of(2), m.focused_window()), (Some("1"), Some(2)));
}

#[test]
fn how_small_a_window_gets_is_learned_and_forgotten() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    let half = rect(&m, 1).w;
    // larger than its tile: it gets that much, from the other one
    assert!(m.learn(1, [half, 700], [half + 200, 700], 4));
    assert!(rect(&m, 1).w >= half + 200 && rect(&m, 2).w < half);
    assert!(!m.learn(1, [half + 200, 700], [half + 202, 700], 4), "that is no news");
    // it was only slow, and does get smaller
    assert!(m.learn(1, [half - 50, 700], [half - 50, 700], 4));
    assert_eq!(rect(&m, 1).w, half);
}

#[test]
fn a_wrong_smallest_size_does_not_stop_resizing() {
    let mut m = desk("");
    open(&mut m, 1..=2);
    let half = rect(&m, 1);
    let wrong = |m: &mut Model| assert!(m.learn(1, [half.w, half.h], [700, half.h], 4));
    wrong(&mut m);
    let a = rect(&m, 1);
    assert_eq!(a.w, 700);
    // dragged to a smaller size: that proves it, and the edge goes from where it was seen
    m.dropped(1, a, Rect { w: 300, ..a }, (0, 0));
    assert!((rect(&m, 1).w - 300).abs() <= 1, "{:?}", rect(&m, 1));
    // the same for the keys, and for a neighbour
    for (win, line) in [(1, "resize shrink width 100 px"), (2, "resize grow width 100 px")] {
        let mut m = desk("");
        open(&mut m, 1..=2);
        wrong(&mut m);
        m.focused(win);
        run(&mut m, line);
        assert!((rect(&m, 1).w - 600).abs() <= 1, "{line}: {:?}", rect(&m, 1));
        // it was right after all: learned again, and from then on believed
        let r = rect(&m, 1);
        assert!(m.learn(1, [r.w, r.h], [700, r.h], 4));
        run(&mut m, line);
        assert_eq!(rect(&m, 1).w, 700, "{line}");
        m.set_monitors(vec![screen(1, 0), screen(2, 1000)]);
        assert!(rect(&m, 1).w < 700, "other screens, other sizes");
    }
}

#[test]
fn hidden_workspaces_are_laid_out_as_they_will_be_seen() {
    let mut m = desk("");
    open(&mut m, 1..=3);
    m.run(&parse_line("layout tabbed").unwrap()[0]);
    let (here, titles) = (m.plan().show, m.plan().titles);
    assert_eq!((here.len(), titles.iter().map(|t| (t.0, t.2)).collect::<Vec<_>>()), (1, vec![(1, false), (2, false), (3, true)]));
    m.run(&parse_line("workspace number 2").unwrap()[0]);
    let p = m.plan();
    assert_eq!((p.show.len(), p.later[0].win, p.later[0].rect, p.titles), (0, 3, here[0].rect, titles));
}

/// Windows of 400 x 300 at least.
fn stubborn(m: &mut Model, wins: std::ops::RangeInclusive<isize>) {
    for w in wins {
        open(m, w..=w);
        m.learn(w, [10, 10], [400, 300], 4);
    }
}

fn icons(m: &Model) -> Vec<Vec<Win>> {
    m.plan().icons.iter().map(|i| i.wins.iter().map(|w| w.0).collect()).collect()
}

fn shown(m: &Model) -> Vec<Win> {
    m.plan().show.iter().map(|p| p.win).collect()
}

#[test]
fn a_window_larger_than_the_screen_stays_on_it() {
    let mut m = desk("");
    open(&mut m, 1..=1);
    m.learn(1, [990, 700], [1200, 700], 4);
    let r = rect(&m, 1);
    assert_eq!((r.x, r.w, icons(&m).len()), (2, 1200, 0)); // next to its border
}

#[test]
fn those_without_room_are_icons_until_one_goes_there() {
    let mut m = desk("auto_split yes");
    stubborn(&mut m, 1..=3); // 1 beside 2 above 3
    assert_eq!((shown(&m), icons(&m).len()), (vec![1, 2, 3], 0));
    stubborn(&mut m, 4..=4);
    // 3 and 4 side by side do not fit in 500: the view goes there
    assert_eq!((shown(&m), m.focused_window()), (vec![3, 4], Some(4)));
    run(&mut m, "zoom out");
    run(&mut m, "zoom out");
    assert_eq!((shown(&m), icons(&m), m.focused_window()), (vec![1, 2], vec![vec![3, 4]], None));
    let p = m.plan();
    assert!(p.hide == [3, 4] && p.icons[0].wins.iter().all(|w| p.icons[0].rect.covers(&w.1)));
    assert_eq!(p.icons[0].border.1, m.look.focused);
    // nothing overlaps
    let all: Vec<Rect> = p.show.iter().map(|s| s.rect).chain([p.icons[0].rect]).collect();
    assert!(all.iter().enumerate().all(|(i, a)| all[..i].iter().all(|b| a.x >= b.right() || b.x >= a.right() || a.y >= b.bottom() || b.y >= a.bottom())));

    // the arrows pass by, and `zoom in` opens them
    run(&mut m, "focus up");
    assert_eq!((m.focused_window(), icons(&m).len()), (Some(2), 1));
    run(&mut m, "focus down");
    assert_eq!((m.focused_window(), icons(&m).len()), (None, 1));
    run(&mut m, "zoom in");
    assert!(shown(&m) == [3, 4] && m.focused_window().is_some());

    // from an icon that was clicked back to all with Alt+Tab
    run(&mut m, "zoom off");
    m.focused(3);
    assert_eq!((shown(&m), m.focused_window()), (vec![3, 4], Some(3)));
    m.focused(1);
    assert_eq!((shown(&m), icons(&m)), (vec![1, 2], vec![vec![3, 4]]));

    // the wheel over them
    let at = m.plan().icons[0].rect.middle();
    m.aim(at);
    run(&mut m, "zoom in");
    assert_eq!(shown(&m), [3, 4]);

    // with room again there are no icons
    m.focused(1);
    m.focused(4);
    m.remove(4);
    assert_eq!((shown(&m), icons(&m).len()), (vec![1, 2, 3], 0));
}

#[test]
fn a_new_window_joins_the_icons_and_is_seen() {
    let mut m = desk("auto_split yes");
    stubborn(&mut m, 1..=4);
    run(&mut m, "zoom off");
    assert_eq!(m.focused_window(), None);
    stubborn(&mut m, 5..=5);
    assert!(shown(&m).contains(&5) && m.focused_window() == Some(5), "{:?}", m.plan());
    run(&mut m, "zoom off");
    // 3 has room again beside the icons of the other two
    assert_eq!((shown(&m), icons(&m).concat().len()), (vec![1, 2, 3], 2));
    // closing one of those in sight does not lead into them
    m.focused(1);
    m.remove(1);
    assert!(shown(&m).contains(&2) && m.focused_window().is_some_and(|w| shown(&m).contains(&w)));
    // each one can be reached, and full screen as well
    for w in 2..=5 {
        m.focused(w);
        assert!(shown(&m).contains(&w) && m.focused_window() == Some(w));
        m.fullscreen(w, true);
        run(&mut m, "focus parent");
        assert!(shown(&m).contains(&w));
        m.fullscreen(w, false);
    }
}

#[test]
fn a_row_without_room_ends_in_icons() {
    let mut m = desk("");
    stubborn(&mut m, 1..=5);
    assert_eq!(shown(&m), [5]);
    run(&mut m, "zoom off");
    assert_eq!((shown(&m), icons(&m)), (vec![1, 2], vec![vec![3], vec![4], vec![5]]));
    let p = m.plan();
    assert!(p.show.iter().all(|s| s.rect.w >= 400) && p.icons[2].rect.right() <= 1000);
}

#[test]
fn the_golden_section() {
    let mut m = desk("auto_split golden");
    open(&mut m, 1..=3);
    assert!((rect(&m, 1).w - 618).abs() < 6 && (rect(&m, 2).h - 480).abs() < 8, "{:?} {:?}", rect(&m, 1), rect(&m, 2));
}

#[test]
fn new_windows_wind_inwards() {
    let mut m = desk("auto_split yes");
    open(&mut m, 1..=5);
    let r: Vec<Rect> = (1..=5).map(|w| rect(&m, w)).collect();
    // beside, below, beside, below
    assert!(r[1].x > r[0].right() - 1 && r[1].y == r[0].y);
    assert!(r[2].y > r[1].bottom() - 1 && r[2].x == r[1].x);
    assert!(r[3].x > r[2].right() - 1 && r[3].y == r[2].y);
    assert!(r[4].y > r[3].bottom() - 1 && r[4].x == r[3].x);
    // the first one keeps its half
    assert!((r[0].w - 500).abs() < 10 && r[0].h > 700);

    // a large tile in the middle of a row is halved itself, and the user's own choice comes first
    let mut m = desk("auto_split yes");
    open(&mut m, 1..=2);
    let half = rect(&m, 1).w;
    m.focused(1);
    run(&mut m, "split h");
    open(&mut m, 3..=3);
    assert!(rect(&m, 3).y == rect(&m, 1).y && rect(&m, 3).w < half / 2 + 5 && rect(&m, 2).w == half);
    // that was for one window only
    open(&mut m, 4..=4);
    assert!(rect(&m, 4).x == rect(&m, 3).x && rect(&m, 4).y > rect(&m, 3).y);

    // tabs get more tabs, and moving to a workspace winds as well
    let mut m = desk("auto_split yes");
    open(&mut m, 1..=1);
    run(&mut m, "layout tabbed");
    open(&mut m, 2..=3);
    assert_eq!(m.plan().strips[0].tabs.len(), 3);
    for _ in 0..3 {
        run(&mut m, "move container to workspace 2");
    }
    run(&mut m, "workspace 2");
    let r: Vec<Rect> = [3, 2, 1].map(|w| rect(&m, w)).to_vec();
    assert!(r[1].x > r[0].x && r[1].y == r[0].y && r[2].y > r[1].y && r[2].x == r[1].x, "{r:?}");
}

#[test]
fn desktop_workspace_1_stays_untiled_and_takes_games_and_orphans() {
    let mut m = desk("desktop_workspace_1 yes\ndefault_border pixel 3");
    // Normal apps on workspace 1 stay free (non-tiled, no border).
    open(&mut m, 1..=2);
    let p = m.plan();
    assert_eq!(p.show.len(), 2);
    assert!(p.show.iter().all(|x| x.floating && x.free && x.border.0 == 0));

    // Moving a normal app from workspace 1 to workspace 2 tiles it there.
    run(&mut m, "move container to workspace 2");
    run(&mut m, "workspace 2");
    assert!(!m.floats(2) && m.space_of(2) == Some("2"));
    let p2 = m.plan();
    let placed2 = p2.show.iter().find(|x| x.win == 2).unwrap();
    assert!(!placed2.floating && !placed2.free && placed2.border.0 == 3);

    // A dialog owned by a managed app on workspace 2 stays on workspace 2.
    m.add(Arrival { win: 10, floating: true, owner: 2, rect: Rect::new(50, 50, 300, 200), ..Arrival::default() });
    assert_eq!(m.space_of(10), Some("2"));

    // An orphaned floating dialog (e.g., Explorer copy dialog with hidden/unmanaged owner) falls back to workspace 1.
    m.add(Arrival { win: 11, floating: true, owner: 999, rect: Rect::new(100, 100, 400, 200), ..Arrival::default() });
    assert_eq!(m.space_of(11), Some("1"));

    // A fullscreen game goes to workspace 1 instead of a separate __game stage.
    m.add(Arrival { win: 12, whole: true, rect: Rect::new(0, 0, 1000, 800), ..Arrival::default() });
    assert_eq!(m.space_of(12), Some("1"));
    assert!(!m.has_games());

    // An out-of-reach (admin) window is pinned to workspace 1, stays free, hides on workspace 2, and cannot move off 1.
    m.add(Arrival { win: 13, floating: true, desktop_only: true, rect: Rect::new(40, 40, 500, 400), ..Arrival::default() });
    assert_eq!(m.space_of(13), Some("1"));
    m.focused(13);
    run(&mut m, "move container to workspace 2");
    assert_eq!(m.space_of(13), Some("1"));
    run(&mut m, "workspace 2");
    assert!(m.plan().hide.contains(&13));

    // Restoring a minimised dialog/fixed-size window on workspace 2 keeps it on workspace 2 instead of jumping to 1.
    m.add(Arrival { win: 14, floating: true, came: Came::Back, rect: Rect::new(60, 60, 300, 200), ..Arrival::default() });
    assert_eq!(m.space_of(14), Some("2"));

    // Full screen is ignored on desktop workspace 1.
    run(&mut m, "workspace 1");
    m.focused(1);
    run(&mut m, "fullscreen toggle");
    assert!(!m.full(1));

    // Stashing a normal app from desktop workspace 1 puts it in scratchpad.floating so `scratchpad show` fetches it.
    m.focused(1);
    run(&mut m, "move scratchpad; workspace 2; scratchpad show");
    assert_eq!((m.space_of(1), m.floats(1)), (Some("2"), true));

    // Toggling desktop_workspace_1 off re-tiles non-floating apps on workspace 1 while keeping dialogs/games floating.
    m.focused(2);
    run(&mut m, "move container to workspace 1");
    m.configure(&Config::parse("desktop_workspace_1 no\ndefault_border pixel 3"));
    assert!(!m.floats(2) && m.floats(11) && m.floats(12));
}

#[test]
fn tiled_workspace_1_respects_taskbar_while_other_workspaces_reclaim_it() {
    let mut m = Model::default();
    m.configure(&Config::parse("desktop_workspace_1 no\nauto_split no\ndefault_border none"));
    let full = Rect::new(0, 0, 1000, 800);
    let with_bar = Rect::new(0, 24, 1000, 728); // 48px bottom taskbar
    let no_bar = Rect::new(0, 24, 1000, 776);
    m.set_monitors(vec![Monitor { id: 1, full, work: with_bar, work_no_bar: Some(no_bar), dpi: 96, shown: String::new() }]);
    open(&mut m, 1..=1);
    assert_eq!(rect(&m, 1), with_bar);
    run(&mut m, "workspace 2");
    open(&mut m, 2..=2);
    assert_eq!(rect(&m, 2), no_bar);
}
