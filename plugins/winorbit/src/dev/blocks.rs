//! Home with blocks taken off and sets of games put away.
use orbit_core::V2;

use super::{Settle, Shot};
use crate::sys::gfx::Gfx;
use crate::ui::map::Map;
use crate::ui::world::GAMES;

pub fn shots(g: &mut Gfx, map: &mut Map, settle: &Settle, shot: &Shot) -> Result<(), String> {
    let before = map.cfg.clone();
    let menu = map.block_entries(GAMES, None);
    let r = map.cam.to_screen(map.world.cluster_rect(GAMES).unwrap_or_default());
    map.menu.open(V2 { x: r.x + 40.0, y: r.y + 40.0 }, false, menu);
    // down to the sets of games, past the sizes
    let moved = map.cfg.place_of(GAMES, false).is_some() as usize;
    (0..3 + moved).for_each(|_| map.menu.step(1));
    map.menu.enter();
    settle(g, map, 0.6)?;
    shot(g, map, "30-games-menu")?;
    map.menu.open = false;
    let titles: Vec<String> = map.src.library.shelves.iter().map(|s| s.title.clone()).collect();
    titles.iter().skip(2).for_each(|t| map.cfg.show_games(t, false));
    ["recent", "settings", "places"].iter().for_each(|b| map.cfg.show_block(b, false));
    map.resync();
    settle(g, map, 1.0)?;
    shot(g, map, "31-fewer-blocks")?;
    titles.iter().for_each(|t| map.cfg.show_games(t, false));
    map.resync();
    settle(g, map, 1.0)?;
    shot(g, map, "32-no-games")?;
    map.cfg = before;
    map.resync();
    Ok(())
}
