//! Home moving to made-up music.
use std::sync::Arc;

use orbit_core::config::{Colours, Effect, Strength, Visual};

use super::{Settle, Shot};
use crate::data::spectrum::{Analyser, Spectrum, HZ};
use crate::sys::gfx::Gfx;
use crate::ui::map::Map;

/// A beat, a bass and a few tones above it, at the moment of a beat.
fn music() -> Spectrum {
    let mut a = Analyser::default();
    let tone = |hz: f32, t: f32| (std::f32::consts::TAU * hz * t).sin();
    let sample = |n: usize| {
        let t = n as f32 / HZ as f32;
        let hit = (-(t % 0.5) * 12.0).exp();
        let chord = [220.0, 330.0, 440.0, 880.0, 1320.0, 2640.0, 5200.0, 7900.0];
        let high: f32 = chord.iter().enumerate().map(|(i, hz)| tone(*hz, t) * 0.09 / (1.0 + i as f32 * 0.5)).sum();
        tone(58.0, t) * 0.5 * hit + tone(110.0, t) * 0.12 + high
    };
    (0..123).map(|f| a.hear(&(f * 400..(f + 1) * 400).map(sample).collect::<Vec<_>>(), 1.0 / 60.0, false)).last().unwrap_or_default()
}

pub fn shots(g: &mut Gfx, map: &mut Map, settle: &Settle, shot: &Shot) -> Result<(), String> {
    let before = map.cfg.clone();
    map.cfg.wallpaper = map.cfg.wallpaper.take().or_else(crate::sys::settings::windows_wallpaper);
    let now = music();
    // longer to measure the GPU from outside
    let secs = std::env::var("WINORBIT_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(0.8);
    let median = |mut ms: Vec<f64>| {
        ms.sort_by(f64::total_cmp);
        ms[ms.len() / 2]
    };
    let mut show = |name: &str, effect, strength, colours| -> Result<(), String> {
        map.cfg.visualiser = Visual { effect, strength, colours, ..Default::default() };
        map.pulse.now = Spectrum::default();
        map.resync();
        settle(g, map, 1.2)?;
        map.pulse.now = if effect == Effect::Off { Spectrum::default() } else { now };
        println!("{name}");
        println!("  {:.2} ms", median(settle(g, map, secs)?));
        shot(g, map, name)
    };
    show("20-music-off", Effect::Off, Strength::Subtle, Colours::Wallpaper)?;
    show("21-ring", Effect::Ring, Strength::Normal, Colours::Theme)?;
    show("22-wallpaper", Effect::Wallpaper, Strength::Normal, Colours::Wallpaper)?;
    show("23-subtle", Effect::Both, Strength::Subtle, Colours::Wallpaper)?;
    show("24-strong", Effect::Both, Strength::Strong, Colours::Wallpaper)?;
    println!("colours: {:.2?}", map.pulse.paper.as_ref().map(|p: &(Arc<str>, _)| p.1));
    map.cfg = before;
    map.pulse.now = Spectrum::default();
    map.resync();
    Ok(())
}
