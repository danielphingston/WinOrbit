//! `winorbit --shots <dir>`: renders real data at several zooms to PNG without opening a
//! window, and reports CPU time per frame while flying between them.
use std::path::Path;
use std::time::Instant;

use orbit_core::{View, V2};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::GetCurrentThread;
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;

use crate::data::loader::Loader;
use crate::data::telemetry;
use crate::store;
use crate::sys::gfx::Gfx;
use crate::sys::shell::save_png;
use crate::sys::windows::WindowList;
use crate::ui::map::Map;
use crate::ui::world::Thing;

const W: u32 = 2560;
const H: u32 = 1440;

pub fn shots(dir: &str) -> Result<(), String> {
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let e = |e: windows::core::Error| e.message();
    let mut g = Gfx::new().map_err(e)?;
    let per_ms = cycles_per_ms();
    let target = g.offscreen(W, H).map_err(e)?;
    let (loader, rx) = Loader::new(HWND::default());
    let out = loader.out.clone();
    telemetry::spawn(std::sync::Arc::new(true.into()), move |t| {
        out.send(crate::data::loader::Msg::Telemetry(t));
    });
    let fresh = std::env::var("WINORBIT_FRESH").is_ok();
    let cfg = if fresh { orbit_core::Config::with_default_pins(&crate::sys::shell::home()) } else { store::load().0 };
    let mut map = Map::new(cfg, store::themes(), loader, W, H, 1.0);
    map.fake_thumbs = true;
    map.set_windows(WindowList::default().list());

    // Lets background data arrive while running frames as fast as they come.
    let settle = |g: &mut Gfx, map: &mut Map, secs: f64| -> Result<Vec<f64>, String> {
        let (t0, mut last, mut ms) = (Instant::now(), Instant::now(), vec![]);
        while t0.elapsed().as_secs_f64() < secs {
            while let Ok(m) = rx.try_recv() {
                let _ = map.accept(m);
            }
            let dt = last.elapsed().as_secs_f64().clamp(0.004, 0.05);
            last = Instant::now();
            map.set_now(map.now + dt);
            map.step(dt);
            let bg = map.theme_now().bg;
            let (t, c0) = (Instant::now(), cycles());
            g.begin_offscreen(&target, bg);
            map.draw(g, &mut vec![]);
            map.draw_hud(g);
            g.end().map_err(e)?;
            ms.push((cycles() - c0) as f64 / per_ms);
            // Pace like a 165 Hz display, or the numbers measure a full GPU queue instead.
            while t.elapsed().as_secs_f64() < 1.0 / 165.0 {
                std::thread::sleep(std::time::Duration::from_micros(300));
            }
        }
        Ok(ms)
    };
    let shot = |g: &mut Gfx, map: &mut Map, name: &str| -> Result<(), String> {
        let bg = map.theme_now().bg;
        g.begin_offscreen(&target, bg);
        map.draw(g, &mut vec![]);
        map.draw_hud(g);
        g.end().map_err(e)?;
        let px = g.read(&target).map_err(e)?;
        save_png(&px, &dir.join(format!("{name}.png"))).map_err(e)
    };
    let report = |name: &str, mut ms: Vec<f64>| {
        ms.sort_by(f64::total_cmp);
        let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
        println!("{name:<12} frames {:>4}  median {:.2} ms  p95 {:.2}  max {:.2}", ms.len(), at(0.5), at(0.95), at(1.0));
    };

    settle(&mut g, &mut map, 5.0)?;
    shot(&mut g, &mut map, "01-home")?;
    map.power_menu();
    map.menu.step(-1);
    let _ = map.menu.enter();
    settle(&mut g, &mut map, 0.6)?;
    shot(&mut g, &mut map, "01b-power")?;
    map.menu.open = false;
    let folder = map.world.items().map(|i| i.spec.thing.clone()).find(|t| matches!(t, Thing::Folder(_)));
    let game = map.world.items().map(|i| i.spec.thing.clone()).find(|t| matches!(t, Thing::Game(_)));
    let stops: Vec<(&str, Option<Thing>)> = vec![
        ("02-hub", Some(Thing::Hub)),
        ("03-windows", Some(Thing::Cluster("windows".into()))),
        ("04-pinned", Some(Thing::Cluster("pinned".into()))),
        ("05-folder", folder),
        ("06-apps", Some(Thing::Cluster("apps".into()))),
        ("07-games", Some(Thing::Cluster("games".into()))),
        ("07b-shelf", map.world.clusters.iter().flat_map(|c| &c.shelves).nth(1).map(|s| Thing::Shelf(s.id.clone()))),
        ("08-game", game),
        ("08b-places", Some(Thing::Cluster("places".into()))),
        ("08c-settings", Some(Thing::Cluster("settings".into()))),
        ("09-recent", Some(Thing::Cluster("recent".into()))),
    ];
    for (name, t) in stops {
        let Some(t) = t else { continue };
        map.fly_to(&t);
        // The in-between state matters as much as the destination.
        let mut ms = settle(&mut g, &mut map, 0.3)?;
        shot(&mut g, &mut map, &format!("{name}-mid"))?;
        ms.extend(settle(&mut g, &mut map, 1.4)?);
        shot(&mut g, &mut map, name)?;
        report(name, ms);
    }
    // The arrow keys, inside a folder and out of it again.
    let outer = map.world.items().map(|i| i.spec.thing.clone()).find(|t| matches!(t, Thing::Folder(_)));
    if let Some(t) = outer {
        map.fly_to(&t);
        settle(&mut g, &mut map, 1.5)?;
        map.pick(Some(t), map.cam.to_world(map.vp));
        for (key, dx, dy) in [("right", 1.0, 0.0); 5].into_iter().chain([("down", 0.0, 1.0); 5]) {
            map.step_focus(dx, dy);
            let at = map.focused().map(|f| map.cam.to_screen(f.1));
            println!("{key:<6} {:?} at {:.0?}", map.hover.as_ref().map(|t| format!("{t:?}")), at.map(|r| (r.x, r.y, r.w)));
        }
        settle(&mut g, &mut map, 1.0)?;
        shot(&mut g, &mut map, "09b-arrows")?;
    }
    // One level further into a nested folder.
    if let Some(t) = map.hits.iter().filter_map(|h| h.thing.clone()).find(|t| matches!(t, Thing::File(_))) {
        map.fly_to(&t);
        report("10-file", settle(&mut g, &mut map, 1.5)?);
        shot(&mut g, &mut map, "10-file")?;
    }
    // Reads a text file, e.g. a huge one, from the folder named in WINORBIT_READ.
    if let Ok(dir) = std::env::var("WINORBIT_READ") {
        map.cfg.pin(orbit_core::command::pin_for(&dir, true));
        map.resync();
        settle(&mut g, &mut map, 0.3)?;
        map.fly_to(&Thing::Folder(dir.as_str().into()));
        settle(&mut g, &mut map, 1.5)?;
        let text = |t: &Thing| matches!(t, Thing::File(p) if p.starts_with(&dir) && crate::data::files::is_text(p));
        let file = map.hits.iter().filter_map(|h| h.thing.clone()).find(text).ok_or("no text file there")?;
        map.fly_to(&file);
        report("10b-read", settle(&mut g, &mut map, 1.5)?);
        shot(&mut g, &mut map, "10b-read")?;
        map.set_now(map.now + 0.05);
        let path = map.open_text().ok_or("the text does not scroll")?;
        let middle = map.vp.center();
        println!("opens on one more scroll: {}", map.filling(middle).is_some());
        let mut ms = vec![];
        for i in 0..120 {
            map.set_now(map.now + 0.05);
            if !map.scroll_text(middle, 9.0) && i == 0 {
                return Err("the wheel does not scroll the text".into());
            }
            ms.extend(settle(&mut g, &mut map, 0.02)?);
        }
        report("10c-scroll", ms);
        shot(&mut g, &mut map, "10c-scroll")?;
        for (share, name) in [(0.5, "10d-middle"), (1.0, "10e-end")] {
            map.assets.reader.jump(&path, share);
            report(name, settle(&mut g, &mut map, 0.4)?);
            shot(&mut g, &mut map, name)?;
        }
    }
    map.cam.fly_home();
    report("home", settle(&mut g, &mut map, 1.2)?);
    map.palette.open_with("ste");
    map.search();
    settle(&mut g, &mut map, 0.5)?;
    shot(&mut g, &mut map, "11-search")?;
    map.palette.close();
    map.search();
    for (view, theme, name) in [(View::Matrix, "liquid_glass", "12-matrix"), (View::Spectra, "minimal_nord", "13-spectra")] {
        map.cfg.view = view;
        map.cfg.theme = theme.into();
        map.apply_theme();
        map.resync();
        report(name, settle(&mut g, &mut map, 1.0)?);
        shot(&mut g, &mut map, name)?;
    }
    // Side apps and a wallpaper, without touching the saved settings.
    let apps = &map.src.apps;
    let docks: Vec<_> = map.world.windows().take(2).map(|(i, _)| i.spec.clone()).collect();
    let sides = [orbit_core::Side::Left, orbit_core::Side::Right];
    let docks: Vec<_> = docks.iter().zip(sides).filter_map(|(s, side)| crate::ui::palette::dock_of(s, side, apps)).collect();
    for d in docks {
        let _ = map.cfg.dock(d);
    }
    map.cfg.view = View::Stellar;
    map.cfg.theme = "helios".into();
    map.cfg.wallpaper = crate::sys::settings::windows_wallpaper();
    map.apply_theme();
    map.resync();
    report("14-docks", settle(&mut g, &mut map, 1.5)?);
    shot(&mut g, &mut map, "14-docks")?;
    // Take a block by its title, drag it down and to the left, then let it snap.
    let at = map.cam.to_screen(map.world.cluster_rect("recent").unwrap_or_default());
    let took = map.take(V2 { x: at.x + 60.0, y: at.y + 10.0 });
    let mut worst = 0f64;
    for i in 1..=60 {
        let from = std::time::Instant::now();
        map.carry(V2 { x: -4.0 * i as f64, y: 2.0 * i as f64 }, i > 50);
        worst = worst.max(from.elapsed().as_secs_f64() * 1000.0);
        settle(&mut g, &mut map, 0.006)?;
    }
    settle(&mut g, &mut map, 0.6)?;
    shot(&mut g, &mut map, "14b-moving")?;
    println!("block taken: {took}, moving it costs at most {worst:.2} ms");
    map.drop_block(false);
    settle(&mut g, &mut map, 0.6)?;
    // Pull the left edge of the settings block inward.
    let at = map.cam.to_screen(map.world.cluster_rect("settings").unwrap_or_default());
    let edge = V2 { x: at.x + 1.0, y: at.center().y };
    map.hover = map.hit(at.center()).and_then(|h| h.thing.clone());
    let (grip, took) = (map.grip(edge), map.take(edge));
    map.carry(V2 { x: 150.0, y: 40.0 }, true);
    settle(&mut g, &mut map, 0.6)?;
    shot(&mut g, &mut map, "14c-resizing")?;
    let now = map.cam.to_screen(map.world.cluster_rect("settings").unwrap_or_default());
    println!("{grip:?}, taken: {took}, left edge moved {:.0} px, right edge {:.0}", now.x - at.x, now.right() - at.right());
    map.drop_block(false);
    settle(&mut g, &mut map, 0.6)?;
    // Scroll one view at a time into a game shelf and back, then let a loose zoom settle.
    let games = map.cam.to_screen(map.world.cluster_rect("games").unwrap_or_default());
    let p = V2 { x: games.x + 60.0, y: games.y + 90.0 };
    let mut depths = vec![map.cam.lz];
    for inward in [true, true, true, true, false, false, false, false] {
        let at = map.aimed(p);
        if map.step_view(at, inward) {
            settle(&mut g, &mut map, 1.5)?;
            depths.push(map.cam.lz);
        }
    }
    println!("one view per notch, depths: {depths:.2?}");
    map.cam.wheel(0.5, games.center());
    settle(&mut g, &mut map, 0.8)?;
    let loose = map.cam.lz;
    map.settle_view(games.center(), true);
    settle(&mut g, &mut map, 1.5)?;
    println!("zoomed to {loose:.2}, settled on {:.2}", map.cam.lz);
    map.cam.fly_home();
    settle(&mut g, &mut map, 1.5)?;
    map.palette.open_with("left ze");
    map.search();
    settle(&mut g, &mut map, 0.5)?;
    shot(&mut g, &mut map, "15-add")?;
    map.palette.close();
    map.search();
    (map.barless, map.tray) = (true, true);
    settle(&mut g, &mut map, 0.6)?;
    shot(&mut g, &mut map, "15a-folded")?;
    map.cfg.buttons_open = true;
    settle(&mut g, &mut map, 0.1)?;
    shot(&mut g, &mut map, "15a-unfolding")?;
    settle(&mut g, &mut map, 0.6)?;
    shot(&mut g, &mut map, "15a-unfolded")?;
    map.toggle_options();
    map.menu.step(1);
    map.menu.step(1);
    settle(&mut g, &mut map, 0.6)?;
    shot(&mut g, &mut map, "15b-options")?;
    map.menu.enter();
    settle(&mut g, &mut map, 0.6)?;
    shot(&mut g, &mut map, "15c-submenu")?;
    map.menu.open = false;
    map.palette.open_with("snip");
    map.search();
    settle(&mut g, &mut map, 0.5)?;
    shot(&mut g, &mut map, "16-snip")?;
    // A small screen, where the buttons at the bottom have to shrink.
    map.palette.close();
    map.search();
    map.resize(1024, 768, 1.0);
    map.fly_to(&Thing::Cluster("games".into()));
    settle(&mut g, &mut map, 1.0)?;
    shot(&mut g, &mut map, "17-small")?;
    // What hiding for long gives back.
    let before = g.memory().map_err(e)?;
    map.assets.reset_gpu();
    g.trim();
    std::thread::sleep(std::time::Duration::from_millis(500));
    println!("video memory: {before} MB, after freeing {} MB", g.memory().map_err(e)?);
    Ok(())
}

/// CPU cycles used by this thread. Unlike wall time this leaves out waiting for the GPU.
fn cycles() -> u64 {
    let mut c = 0;
    unsafe {
        let _ = QueryThreadCycleTime(GetCurrentThread(), &mut c);
    }
    c
}

fn cycles_per_ms() -> f64 {
    let (t, c) = (Instant::now(), cycles());
    while t.elapsed().as_millis() < 50 {}
    (cycles() - c) as f64 / 50.0
}
