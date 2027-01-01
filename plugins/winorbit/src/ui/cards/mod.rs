//! One card, at any size.
//!
//! There are no detail "levels": every element's position, size and opacity is a continuous
//! function of the card's current size on screen. A 20 px icon becomes a labelled tile, then
//! a header with live contents, purely by the camera moving closer.
mod contents;
mod game;
mod parts;
mod plain;
mod text;
mod tile;
mod window;

use std::collections::HashMap;

use orbit_core::{Camera, Col, Theme, R};

pub use contents::entry_spec;
pub use text::draw_text;
use super::a;
use super::assets::Assets;
use super::hud::Action;
use super::world::{Body, Spec, Thing};
use crate::data::telemetry::Telemetry;
use crate::sys::gfx::Gfx;
use crate::sys::windows::ThumbReq;

pub struct Hit {
    pub rect: R,
    pub act: Action,
    pub thing: Option<Thing>,
}

/// An ancestor of what is in the middle of the screen.
#[derive(Clone, PartialEq)]
pub struct Crumb {
    pub title: String,
    pub world: R,
}

pub struct Painter<'a> {
    pub g: &'a mut Gfx,
    pub assets: &'a mut Assets,
    pub t: Theme,
    pub cam: &'a Camera,
    pub vp: R,
    /// Physical pixels per logical pixel.
    pub s: f64,
    /// Nothing is pointed at before it is touched, so buttons that wait for that are always there.
    pub touch: bool,
    pub unix: i64,
    pub tele: &'a Telemetry,
    pub hover: Option<&'a Thing>,
    pub selected: Option<isize>,
    pub hits: &'a mut Vec<Hit>,
    pub crumbs: &'a mut Vec<Crumb>,
    pub thumbs: &'a mut Vec<ThumbReq>,
    /// Draw stand-ins instead of asking DWM for live previews.
    pub fake_thumbs: bool,
    /// See [`super::map::Map::pictures`].
    pub pictures: &'a HashMap<isize, bool>,
    /// Opacity applied to everything drawn.
    pub alpha: f64,
}

impl Painter<'_> {
    pub fn c(&self, c: Col, alpha: f64) -> Col {
        a(c, alpha * self.alpha)
    }

    fn hovered(&self, t: &Thing) -> bool {
        self.hover == Some(t)
    }

    pub fn crumb(&mut self, title: &str, sr: &R) {
        let c = self.vp.center();
        if self.cam.lz - self.cam.home_lz() < 0.1 {
            return; // at home, whatever happens to be in the middle is not where we are
        }
        if sr.contains(c) && (sr.w > self.vp.w * 0.5 || sr.h > self.vp.h * 0.6) {
            self.crumbs.push(Crumb { title: title.into(), world: self.cam.to_world(*sr) });
        }
    }

    pub fn card(&mut self, sr: R, spec: &Spec) {
        if !sr.intersects(&self.vp) || sr.w < 2.0 || self.alpha < 0.01 {
            return;
        }
        self.hits.push(Hit { rect: sr, act: Action::Primary(spec.thing.clone()), thing: Some(spec.thing.clone()) });
        match &spec.body {
            Body::Window(w) => self.window(sr, spec, w),
            Body::Game(g) => self.game(sr, spec, g),
            _ => self.plain(sr, spec),
        }
    }
}
