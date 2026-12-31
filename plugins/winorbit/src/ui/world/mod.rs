//! What is on the map and where, with springs on everything that can move.
mod blocks;
mod cluster;
mod specs;
mod sync;
mod types;

use std::sync::Arc;

use orbit_core::{Spring, SpringRect, R};

pub use blocks::{Fill, GAMES, WINDOWS};
pub use cluster::reduced;
pub use specs::{command_for, dock_window, pin_thing};
pub use types::{Body, Cluster, Item, Shelf, Sources, Spec, Thing};
use crate::sys::windows::Win;

/// Block id of the hub; the clusters use their own.
pub const HUB: &str = "hub";

pub struct World {
    pub hub: SpringRect,
    hub_goal: R,
    pub clusters: Vec<Cluster>,
    /// The blocks that can be taken off home, with their titles, whether they are there or not.
    pub optional: Vec<(Arc<str>, String)>,
    /// What stands in blocks and sets that are not shown.
    away: Vec<Spec>,
    pub bounds: R,
    aspect: f64,
    /// A tablet that is held upright. It has a layout of its own.
    pub upright: bool,
    pub home: String,
    /// A block being moved or resized by the user, and where it is now.
    pub held: Option<(Arc<str>, R)>,
    /// Stiffness of everything moving into place.
    pub pace: f64,
}

/// Prefix of the shell address of an installed app.
pub const APPS_FOLDER: &str = r"shell:AppsFolder\";

/// Fraction of a window card's height used by its caption.
pub const CAPTION: f64 = 0.105;

/// Where the live preview sits inside a window's cell. Linear in the cell, so the camera can
/// be placed such that the preview covers the real window exactly. On a workspace it is all of the cell.
pub fn preview_rect(cell: R, thing: &Thing, win: &Win) -> R {
    if in_place(thing, win) {
        return cell;
    }
    let cap = cell.h * CAPTION;
    let area = R::new(cell.x, cell.y + cap, cell.w, cell.h - cap);
    area.fit((win.rect.w / win.rect.h).clamp(0.3, 4.0))
}

/// Whether this card is part of the picture of a workspace.
pub fn in_place(thing: &Thing, win: &Win) -> bool {
    matches!(thing, Thing::Window(_)) && win.space.is_some()
}

impl World {
    pub fn new(aspect: f64) -> Self {
        Self { hub: SpringRect::default(), hub_goal: R::default(), clusters: vec![], optional: vec![], away: vec![], bounds: R::default(), aspect, upright: false, home: crate::sys::shell::home(), held: None, pace: 13.0 }
    }

    pub fn set_shape(&mut self, aspect: f64, upright: bool) {
        (self.aspect, self.upright) = (aspect, upright);
    }

    /// Moves a block without laying it out again. `glide` lets it spring there.
    pub fn carry(&mut self, id: &str, to: R, glide: bool) {
        let shift = |goal: &mut R, place: &mut SpringRect, dx: f64, dy: f64| {
            let by = |r: R| R::new(r.x + dx, r.y + dy, r.w, r.h);
            *goal = by(*goal);
            if !glide {
                *place = SpringRect::at(by(place.get()));
            }
        };
        if id == HUB {
            let (dx, dy) = (to.x - self.hub_goal.x, to.y - self.hub_goal.y);
            shift(&mut self.hub_goal, &mut self.hub, dx, dy);
        } else if let Some(c) = self.clusters.iter_mut().find(|c| &*c.id == id) {
            let (dx, dy) = (to.x - c.goal.x, to.y - c.goal.y);
            shift(&mut c.goal, &mut c.place, dx, dy);
            c.shelves.iter_mut().for_each(|s| shift(&mut s.goal, &mut s.place, dx, dy));
            c.items.iter_mut().for_each(|i| shift(&mut i.goal, &mut i.place, dx, dy));
        }
    }

    /// Every block with where it belongs: the hub and the clusters.
    pub fn blocks(&self) -> impl Iterator<Item = (&str, R)> {
        std::iter::once((HUB, self.hub_goal)).chain(self.clusters.iter().map(|c| (&*c.id, c.goal)))
    }

    /// Puts everything at its goal immediately (used while the map is hidden).
    pub fn snap(&mut self) {
        self.hub = SpringRect::at(self.hub_goal);
        for c in &mut self.clusters {
            c.place = SpringRect::at(c.goal);
            c.items.retain(|i| !i.leaving);
            for s in &mut c.shelves {
                s.place = SpringRect::at(s.goal);
            }
            for i in &mut c.items {
                i.place = SpringRect::at(i.goal);
                (i.show, i.delay) = (Spring::at(1.0), 0.0);
            }
        }
    }

    pub fn step(&mut self, dt: f64) -> bool {
        let pace = self.pace;
        let mut moving = self.hub.settle(self.hub_goal, pace, dt);
        for c in &mut self.clusters {
            moving |= c.place.settle(c.goal, pace, dt);
            for s in &mut c.shelves {
                moving |= s.place.settle(s.goal, pace, dt);
            }
            for i in &mut c.items {
                moving |= i.place.settle(i.goal, pace, dt);
                moving |= i.lit.settle(i.lit_goal, 18.0, dt, 0.004);
                if i.delay > 0.0 {
                    i.delay -= dt;
                    moving = true;
                } else {
                    moving |= i.show.settle(if i.leaving { 0.0 } else { 1.0 }, 16.0, dt, 0.004);
                }
            }
            c.items.retain(|i| !(i.leaving && i.show.x < 0.01));
        }
        moving
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.clusters.iter().flat_map(|c| &c.items).filter(|i| !i.leaving)
    }

    /// Everything there is, also what is not shown.
    pub fn specs(&self) -> impl Iterator<Item = &Spec> {
        self.items().map(|i| &i.spec).chain(&self.away)
    }

    pub fn windows(&self) -> impl Iterator<Item = (&Item, &Win)> {
        self.clusters
            .iter()
            .filter(|c| &*c.id == WINDOWS)
            .flat_map(|c| &c.items)
            .filter(|i| !i.leaving)
            .filter_map(|i| match (&i.spec.thing, &i.spec.body) {
                (Thing::Window(_), Body::Window(w)) => Some((i, w)),
                _ => None,
            })
    }

    /// The place beside home that currently shows this window.
    pub fn dock_of(&self, hwnd: isize) -> Option<(&Item, &Win)> {
        self.items().find_map(|i| match (&i.spec.thing, &i.spec.body) {
            (Thing::Dock(_), Body::Window(w)) if w.hwnd == hwnd => Some((i, w)),
            _ => None,
        })
    }

    /// Goal rect of a window's live preview, in world units.
    pub fn window_preview(&self, hwnd: isize) -> Option<(R, &Win)> {
        self.windows().find(|(_, w)| w.hwnd == hwnd).map(|(i, w)| (preview_rect(i.goal, &i.spec.thing, w), w))
    }

    fn space_of(&self, t: &Thing) -> Option<&Shelf> {
        let win_cluster = self.clusters.iter().find(|c| &*c.id == WINDOWS)?;
        let shelf = |id: &Arc<str>| win_cluster.shelves.iter().find(|s| s.id == *id && s.screen.is_some());
        match t {
            Thing::Shelf(id) => shelf(id),
            Thing::Window(h) => self.windows().find(|(_, w)| w.hwnd == *h).and_then(|(i, _)| shelf(i.spec.shelf.as_ref()?)),
            _ => None,
        }
    }

    /// The workspace shelf id of a tiled window, if any.
    pub fn window_space(&self, hwnd: isize) -> Option<&Arc<str>> {
        self.space_of(&Thing::Window(hwnd)).map(|s| &s.id)
    }

    /// The picture of a workspace, for that or a window on it.
    pub fn picture_of(&self, t: &Thing) -> Option<R> {
        self.space_of(t)?.picture()
    }

    pub fn share_space(&self, a: isize, b: isize) -> bool {
        let space = self.window_space(a);
        space.is_some() && space == self.window_space(b)
    }

    /// The topmost window of a workspace.
    pub fn front_of(&self, t: &Thing) -> Option<isize> {
        let id = &self.space_of(t)?.id;
        self.windows().filter(|(i, _)| i.spec.shelf.as_ref() == Some(id)).last().map(|(_, w)| w.hwnd)
    }

    pub fn cluster_rect(&self, id: &str) -> Option<R> {
        self.clusters.iter().find(|c| &*c.id == id).map(|c| c.goal)
    }

    pub fn rect_of(&self, t: &Thing) -> Option<R> {
        match t {
            Thing::Hub => Some(self.hub_goal),
            Thing::Cluster(id) => self.cluster_rect(id),
            Thing::Shelf(id) => self.clusters.iter().flat_map(|c| &c.shelves).find(|s| s.id == *id).map(|s| s.goal),
            _ => self.items().find(|i| i.spec.thing == *t).map(|i| i.goal),
        }
    }

    pub fn light(&mut self, on: impl Fn(&Spec) -> bool) {
        for i in self.clusters.iter_mut().flat_map(|c| &mut c.items) {
            i.lit_goal = on(&i.spec) as u8 as f64;
        }
    }
}
