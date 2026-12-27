//! On a real desktop, with windows of a process of its own: `cargo test -p orbit-wm live_ -- --ignored --test-threads 1`
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use orbit_wm::core::geom::Rect;
use orbit_wm::core::tree::Win;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

use super::cloak::Cloak;
use super::windows::{self, Sort};
use super::{focus, restore, screens};

/// Windows stretches programs that know nothing of scaling, and rounds their places to whole pixels of theirs.
fn near(a: Rect, b: Rect) -> bool {
    a.grown_since(&b).iter().all(|g| g.1.abs() <= 4)
}

struct Other(Child, Win);

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait(what: &str, ok: impl Fn() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(3), "waited in vain: {what}");
        sleep(Duration::from_millis(20));
    }
}

fn open(title: &str, x: i32) -> Other {
    let form = format!(
        "Add-Type -A System.Windows.Forms; $f=New-Object Windows.Forms.Form; $f.Text='{title}'; $f.StartPosition='Manual'; $f.Left={x}; $f.Top=200; [void]$f.ShowDialog()"
    );
    let mut other = Other( Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &form]).spawn().unwrap(), 0);
    let find = || windows::all().into_iter().find(|&w| windows::shown(w) && windows::about(w).title == title);
    let start = Instant::now();
    loop {
        if let Some(w) = find() {
            other.1 = w;
            return other;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{title} did not open");
        sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "opens windows"]
fn live_windows_are_hidden_moved_and_given_back() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (a, b) = (open("orbit-wm test A", 200), open("orbit-wm test B", 700));
    let mut cloak = Cloak::new();
    let screen = screens::all()[0].clone();
    println!("screen {screen:?}");
    assert_eq!((windows::sort(a.1, screen.full), windows::sort(b.1, screen.full)), (Sort::Tile, Sort::Tile));
    let before = restore::look(a.1).unwrap();
    let was = windows::frame(a.1).unwrap();

    let to = Rect::new(screen.work.x + 40, screen.work.y + 40, 700, 500);
    windows::place(a.1, to);
    for ms in [50, 200, 500] {
        sleep(Duration::from_millis(ms));
        println!("sent to {to:?}, is at {:?}", windows::frame(a.1));
    }
    windows::place(a.1, to);
    wait("the frame fills its place", || windows::frame(a.1).is_some_and(|f| near(f, to)));

    focus::give(Some(a.1));
    wait("A has the focus", || focus::front() == a.1);

    cloak.hide(a.1);
    assert!(windows::cloaked(a.1), "really cloaked");
    assert!(!windows::minimised(a.1) && windows::shown(a.1));
    println!("focus after hiding the window that had it: {:#x} (A {:#x}, B {:#x})", focus::front(), a.1, b.1);

    focus::give(Some(b.1));
    wait("B has the focus", || focus::front() == b.1);
    assert!(cloak.show(a.1));
    assert!(!windows::cloaked(a.1), "really back");
    focus::give(Some(a.1));
    wait("A has the focus again", || focus::front() == a.1);

    focus::give(None);
    wait("the desktop has the focus", focus::nobody);

    // as after a crash: hidden, marked, and only the notes know
    windows::mark(a.1, Some("2"));
    cloak.hide(a.1);
    let start = Instant::now();
    assert!(cloak.show(a.1));
    cloak.hide(a.1);
    println!("showing and hiding took {:?}", start.elapsed());
    restore::give_back(&[(a.1, before)].into(), &mut Cloak::new());
    wait("A is where it was", || !windows::cloaked(a.1) && !windows::marked(a.1) && windows::frame(a.1).is_some_and(|f| near(f, was)));
}
