//! Pictures of the row at the bottom right, folded, open and with the sound menu.
use std::sync::Arc;

use crate::data::telemetry::Telemetry;
use crate::sys::audio::{Output, Sound};
use crate::sys::gfx::Gfx;
use crate::sys::link::Link;
use crate::ui::map::Map;

pub fn shots(
    g: &mut Gfx,
    map: &mut Map,
    settle: &dyn Fn(&mut Gfx, &mut Map, f64) -> Result<Vec<f64>, String>,
    shot: &dyn Fn(&mut Gfx, &mut Map, &str) -> Result<(), String>,
) -> Result<(), String> {
    (map.barless, map.tray) = (true, true);
    settle(g, map, 0.6)?;
    shot(g, map, "15a-folded")?;
    map.cfg.buttons_open = true;
    settle(g, map, 0.1)?;
    shot(g, map, "15a-unfolding")?;
    settle(g, map, 0.6)?;
    shot(g, map, "15a-unfolded")?;
    let output = |name: &str, on| Output { id: name.into(), name: name.into(), on };
    map.sound_menu(Sound { level: 44, muted: false }, vec![output("Speakers", true), output("Headphones", false)]);
    settle(g, map, 0.6)?;
    map.heard(Sound { level: 44, muted: false });
    map.tele = Arc::new(Telemetry { battery: Some((15, false)), link: Link::Wifi(3), ..(*map.tele).clone() });
    shot(g, map, "15a-sound")?;
    map.menu.open = false;
    settle(g, map, 0.6)?;
    Ok(())
}
