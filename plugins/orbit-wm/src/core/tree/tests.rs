use super::*;
use crate::core::arrange::Layout;
use crate::core::geom::{Dir, Rect};

const TABBED: Shape = Shape::Tabs(Tabs::Tabbed);
const STACKED: Shape = Shape::Tabs(Tabs::Stacked);
const SCREEN: Rect = Rect { x: 0, y: 0, w: 1000, h: 800 };

fn of(n: isize) -> Tree {
    let mut t = Tree::default();
    (1..=n).for_each(|w| t.insert(w));
    t
}

fn at(t: &Tree, w: Win) -> Rect {
    t.arrange(SCREEN, 0, 20, &|_| [0, 0]).wins.iter().find(|x| x.0 == w).unwrap().1
}

/// Every link holds, shares add up, and only `split` leaves a split with one child.
fn check(t: &Tree) {
    for (&id, n) in &t.nodes {
        if id != ROOT {
            assert!(t.kids(n.parent).contains(&id), "{id} is lost: {t:?}");
            assert!(!matches!(&n.kind, Kind::Split { kids, .. } if kids.is_empty()), "{t:?}");
        }
        let kids = t.kids(id);
        let sum: f64 = kids.iter().map(|k| t.nodes[k].share).sum();
        assert!(kids.is_empty() || (sum - 1.0).abs() < 1e-6, "{sum} {t:?}");
        assert!(kids.iter().all(|k| t.nodes[k].parent == id && t.nodes[k].share > 0.0));
    }
    assert!(t.nodes.contains_key(&t.focus));
    assert!(t.nodes.contains_key(&t.zoom) && t.holds(t.zoom, t.focus), "the focus is out of sight: {t:?}");
    assert_eq!(t.focused().is_some(), !t.is_empty());
}

#[test]
fn windows_open_side_by_side_and_below_after_split() {
    let mut t = of(2);
    assert_eq!((at(&t, 1), at(&t, 2)), (Rect::new(0, 0, 500, 800), Rect::new(500, 0, 500, 800)));
    t.split(Some(Axis::Down));
    t.insert(3);
    assert_eq!(at(&t, 3), Rect::new(500, 400, 500, 400));
    // closing it gives the room back and removes the split
    t.remove(3);
    assert_eq!(at(&t, 2), Rect::new(500, 0, 500, 800));
    assert_eq!((t.nodes.len(), t.focused()), (3, Some(2)));
}

#[test]
fn focus_goes_that_way_and_remembers_where_it_was() {
    let mut t = of(2);
    t.split(Some(Axis::Down));
    t.insert(3);
    t.focus_dir(Dir::Up);
    assert!(t.focus_dir(Dir::Left) && t.focused() == Some(1));
    assert!(t.focus_dir(Dir::Right) && t.focused() == Some(2), "not 3");
    assert!(!t.focus_dir(Dir::Right) && !t.focus_dir(Dir::Up) && t.focused() == Some(2));
}

#[test]
fn moving_swaps_enters_and_leaves_splits() {
    let mut t = of(3);
    assert!(t.move_dir(Dir::Left));
    assert_eq!(t.windows(), [1, 3, 2]);
    // up: out of the row, above everything
    assert!(t.move_dir(Dir::Up));
    assert_eq!((at(&t, 3), at(&t, 1)), (Rect::new(0, 0, 1000, 400), Rect::new(0, 400, 500, 400)));
    assert!(!t.move_dir(Dir::Up));
    // down again: into the row, beside the one that had the focus there
    assert!(t.move_dir(Dir::Down));
    assert_eq!(t.windows().len(), 3);
    assert_eq!(at(&t, 3).h, 800);
    check(&t);
}

#[test]
fn a_whole_split_can_be_selected_and_moved() {
    let mut t = of(2);
    t.split(Some(Axis::Down));
    t.insert(3);
    t.focus_parent();
    assert_eq!(t.selected(), [2, 3]);
    assert!(t.move_dir(Dir::Left));
    assert_eq!(t.windows(), [2, 3, 1]);
    t.focus_child();
    assert_eq!(t.selected(), [3]);
    check(&t);
}

#[test]
fn an_edge_moves_and_only_its_neighbour_gives_way() {
    let mut t = of(3);
    let now = t.arrange(SCREEN, 0, 20, &|_| [0, 0]);
    assert_eq!(t.resize(1, Dir::Right, Amount::Pixels(100), &now), Some(vec![2]));
    let near = |t: &Tree, w, want: i32| (at(t, w).w - want).abs() <= 1;
    assert!(near(&t, 1, 433) && near(&t, 2, 233) && near(&t, 3, 333), "{:?}", [1, 2, 3].map(|w| at(&t, w).w));
    assert!(t.resize(1, Dir::Left, Amount::Percent(10), &now).is_none() && t.resize(1, Dir::Up, Amount::Percent(10), &now).is_none());
    assert_eq!(t.resize(1, Dir::Right, Amount::Percent(-500), &now), Some(vec![1]));
    assert!(near(&t, 1, 50));
}

#[test]
fn swapped_windows_trade_places() {
    let mut t = of(3);
    t.swap(1, 3);
    assert_eq!((t.windows(), t.focused()), (vec![3, 2, 1], Some(1)));
}

#[test]
fn nothing_is_ever_lost_or_covered() {
    let mut seed = 7u64;
    let mut rnd = |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let dirs = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];
    let shapes = [Reshape::Turn, Reshape::To(TABBED), Reshape::To(STACKED), Reshape::Next(vec![TABBED, Shape::Split(None)])];
    let (mut t, mut open, mut next) = (Tree::default(), vec![], 1);
    for _ in 0..20_000 {
        let dir = dirs[rnd(4) as usize];
        match rnd(13) {
            0 | 1 if open.len() < 9 => {
                t.insert(next);
                open.push(next);
                next += 1;
            }
            2 if !open.is_empty() => {
                let w = open.swap_remove(rnd(open.len() as u64) as usize);
                assert!(t.remove(w));
            }
            3 => t.split([None, Some(Axis::Across), Some(Axis::Down)][rnd(3) as usize]),
            4 => t.layout(&shapes[rnd(4) as usize]),
            5 => t.focus_parent(),
            6 => t.focus_child(),
            7 => drop(t.focus_dir(dir)),
            8 if !open.is_empty() => {
                let now = t.arrange(SCREEN, 4, 20, &|_| [0, 0]);
                t.resize(open[rnd(open.len() as u64) as usize], dir, Amount::Pixels(rnd(200) as i32 - 100), &now);
            }
            9 if open.len() > 1 => t.swap(open[0], open[open.len() - 1]),
            10 => drop(t.zoom_in()),
            11 => drop(t.zoom_out()),
            _ => drop(t.move_dir(dir)),
        }
        check(&t);
        let mut has = t.windows();
        has.sort();
        open.sort();
        assert_eq!(has, open);
        // a huge screen, as splits deep in each other get smaller than a pixel on a real one
        let huge = Rect::new(0, 0, 1_000_000_000, 800_000_000);
        let wins = t.arrange(huge, 0, 0, &|_| [0, 0]).wins;
        assert_eq!(wins.iter().map(|w| w.0).collect::<Vec<_>>(), t.seen());
        let sum: i64 = wins.iter().map(|(_, r)| r.w as i64 * r.h as i64).sum();
        assert!(wins.is_empty() || sum == 800_000_000_000_000_000, "{sum} {wins:?}");
    }
}

#[test]
fn zooming_goes_split_by_split_down_to_the_window() {
    let mut t = of(2);
    t.split(Some(Axis::Down));
    t.insert(3); // 1 | 2 over 3
    assert!(t.zoom_in());
    assert_eq!((t.seen(), at(&t, 3)), (vec![2, 3], Rect::new(0, 400, 1000, 400)));
    assert!(t.zoom_in());
    assert_eq!((t.seen(), at(&t, 3)), (vec![3], SCREEN));
    assert!(!t.zoom_in());
    assert!(t.zoom_out() && t.zoom_out() && !t.zoom_out());
    assert_eq!(t.seen(), [1, 2, 3]);
}

#[test]
fn what_gets_the_focus_comes_into_sight() {
    let mut t = of(2);
    t.split(Some(Axis::Down));
    t.insert(3);
    (0..2).for_each(|_| _ = t.zoom_in());
    assert!(t.focus_dir(Dir::Up));
    assert_eq!(t.seen(), [2, 3]);
    t.focus(1);
    assert_eq!(t.seen(), [1, 2, 3]);
    // closed while it had the screen to itself: its neighbours are seen
    t.focus(3);
    (0..2).for_each(|_| _ = t.zoom_in());
    t.remove(3);
    check(&t);
    assert_eq!(t.focused(), Some(2));
    // a new window opens next to the one zoomed into
    let mut t = of(2);
    t.zoom_in();
    t.insert(3);
    assert_eq!(t.seen(), [1, 2, 3]);
}

#[test]
fn tabs_show_one_window_under_the_titles_of_all() {
    let mut t = of(3);
    t.layout(&Reshape::To(TABBED));
    let l = t.arrange(SCREEN, 10, 20, &|_| [0, 0]);
    assert_eq!((t.seen(), &l.wins[..]), (vec![3], &[(3, Rect::new(0, 20, 1000, 780))][..]));
    let titles = |l: &Layout| l.strips[0].tabs.iter().map(|t| (t.win, t.rect, t.on)).collect::<Vec<_>>();
    let across = [Rect::new(0, 0, 333, 20), Rect::new(333, 0, 333, 20), Rect::new(666, 0, 334, 20)];
    assert_eq!(titles(&l), [(1, across[0], false), (2, across[1], false), (3, across[2], true)]);
    // left and right go through tabs, up and down leave them
    assert!(!t.focus_dir(Dir::Up) && t.focus_dir(Dir::Left) && t.seen() == [2]);
    t.layout(&Reshape::To(STACKED));
    assert_eq!(at(&t, 2), Rect::new(0, 60, 1000, 740));
    assert!(!t.focus_dir(Dir::Left) && t.focus_dir(Dir::Down) && t.seen() == [3]);
    // there is no edge to move between them
    let now = t.arrange(SCREEN, 0, 20, &|_| [0, 0]);
    assert!(t.resize(3, Dir::Up, Amount::Percent(10), &now).is_none());
    t.layout(&Reshape::Turn);
    assert_eq!((t.seen().len(), at(&t, 1).h), (3, 800), "side by side as before");
}

#[test]
fn a_split_can_be_a_tab_and_tabs_part_of_a_split() {
    let mut t = of(2);
    t.layout(&Reshape::To(TABBED));
    t.split(Some(Axis::Down));
    t.insert(3); // tab 1, tab 2 over 3
    let l = t.arrange(SCREEN, 0, 20, &|_| [0, 0]);
    assert_eq!((t.seen(), l.strips[0].tabs[1].win, l.strips[0].tabs[1].all.clone()), (vec![2, 3], 3, vec![2, 3]));
    t.focus(1);
    assert_eq!(t.seen(), [1]);
    // back to the window of the split that had the focus
    assert!(t.focus_dir(Dir::Right) && t.focused() == Some(3));
    t.remove(1);
    assert!(t.tabs(ROOT).is_some(), "the last tab stays one");
    check(&t);
    (2..=3).for_each(|w| _ = t.remove(w));
    t.insert(4);
    assert!(t.tabs(ROOT).is_none(), "an empty workspace starts anew");
    // beside: the edge of the tabs as a whole moves
    let mut t = of(2);
    t.split(None);
    t.layout(&Reshape::To(TABBED));
    t.insert(3);
    let now = t.arrange(SCREEN, 0, 20, &|_| [0, 0]);
    assert!(t.resize(3, Dir::Left, Amount::Pixels(100), &now).is_some());
    assert_eq!((at(&t, 1).w, at(&t, 3)), (400, Rect::new(400, 20, 600, 780)));
    // going there from outside shows the tab that was in front, not the nearest one
    t.focus(1);
    assert!(t.focus_dir(Dir::Right) && t.focused() == Some(3));
}

#[test]
fn layouts_take_turns() {
    let mut t = of(2);
    let all = Reshape::Next(vec![STACKED, TABBED, Shape::Split(None)]);
    let mut turn = || {
        t.layout(&all);
        t.tabs(ROOT)
    };
    assert_eq!([turn(), turn(), turn()], [Some(Tabs::Stacked), Some(Tabs::Tabbed), None]);
}

#[test]
fn a_group_that_is_all_there_is_cannot_leave() {
    let mut t = of(2);
    t.layout(&Reshape::To(TABBED));
    t.split(Some(Axis::Down));
    t.remove(1);
    t.focus_parent();
    assert!(!t.move_dir(Dir::Up));
    check(&t);
}
