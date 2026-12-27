//! From one zoom to the next, as if a camera moved: what the picture of the screen before does while the windows change below.
use std::collections::BTreeMap;

use super::geom::Rect;
use super::model::Model;
use super::tree::Id;

/// Where everything was on a workspace at one time.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    space: String,
    zoom: Id,
    /// The whole room for tiles.
    area: Rect,
    /// Each part of the tree that is seen. What is in a tile with icons is where that is.
    places: BTreeMap<Id, Rect>,
}

/// The part `from` of the screen, as it was, becomes `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flight {
    /// No more than this part of the screen is covered.
    pub area: Rect,
    pub from: Rect,
    pub to: Rect,
}

/// `r`, moved and scaled as `from` has to be to become `to`.
fn carried(r: Rect, from: Rect, to: Rect) -> Rect {
    let (kx, ky) = (to.w as f64 / from.w.max(1) as f64, to.h as f64 / from.h.max(1) as f64);
    let at = |v: i32, a: i32, k: f64, b: i32| b + ((v - a) as f64 * k).round() as i32;
    let (x, y) = (at(r.x, from.x, kx, to.x), at(r.y, from.y, ky, to.y));
    Rect::new(x, y, at(r.right(), from.x, kx, to.x) - x, at(r.bottom(), from.y, ky, to.y) - y)
}

impl Model {
    /// What is seen now on the workspace in use. None while one window has the whole screen.
    pub fn scene(&self) -> Option<Scene> {
        let s = self.spaces.get(self.here()).filter(|s| s.full.is_none())?;
        let layout = self.layout(s);
        let place = |id: Id| layout.place(id).or_else(|| layout.icons.iter().find(|i| s.tree.holds(i.id, id)).map(|i| i.rect));
        Some(Scene {
            space: self.here().to_string(),
            zoom: s.tree.zoom,
            area: self.monitors[s.monitor].work,
            places: s.tree.nodes.keys().filter_map(|&id| Some((id, place(id)?))).collect(),
        })
    }
}

impl Scene {
    /// The way from here to `next`. None if that is no zoom in or out.
    pub fn fly(&self, next: &Scene) -> Option<Flight> {
        if (&self.space, self.area) != (&next.space, next.area) || self.zoom == next.zoom {
            return None;
        }
        let area = self.area;
        if let Some(&tile) = self.places.get(&next.zoom) {
            // the tile grows, and what is around it leaves the screen
            return Some(Flight { area, from: area, to: carried(area, tile, *next.places.get(&next.zoom)?) });
        }
        // the group shrinks into its tile, and the others are there already
        Some(Flight { area, from: *self.places.get(&self.zoom)?, to: *next.places.get(&self.zoom)? })
    }
}

impl Flight {
    /// Where the picture is, and how much of it is seen, after the part `t` of the way. It has almost arrived by the time that
    /// it begins to fade, and until then programs can draw themselves at their new size.
    pub fn at(&self, t: f64) -> (Rect, u8) {
        let t = t.clamp(0.0, 1.0);
        let k = 1.0 - (1.0 - t).powi(4); // fast at first, so that it feels like an answer
        let mix = |a: i32, b: i32| a + ((b - a) as f64 * k).round() as i32;
        let (a, b) = (self.from, self.to);
        let (x, y) = (mix(a.x, b.x), mix(a.y, b.y));
        let r = Rect::new(x, y, (mix(a.right(), b.right()) - x).max(1), (mix(a.bottom(), b.bottom()) - y).max(1));
        (r, (((1.0 - t) / 0.45).min(1.0) * 255.0) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 0, w: 1000, h: 800 };

    fn scene(zoom: Id, places: &[(Id, Rect)]) -> Scene {
        Scene { space: "1".into(), zoom, area: AREA, places: places.iter().copied().collect() }
    }

    #[test]
    fn a_group_grows_out_of_its_tile_and_back() {
        let (left, right) = (Rect::new(0, 0, 500, 800), Rect::new(500, 0, 500, 800));
        let far = scene(1, &[(1, AREA), (2, left), (3, right), (4, right)]);
        let near = scene(3, &[(3, AREA), (4, Rect::new(0, 0, 1000, 400))]);
        // the right half becomes everything
        assert_eq!(far.fly(&near), Some(Flight { area: AREA, from: AREA, to: Rect::new(-1000, 0, 2000, 800) }));
        assert_eq!(near.fly(&far), Some(Flight { area: AREA, from: AREA, to: right }));
        assert!(far.fly(&far).is_none());
        assert!(far.fly(&Scene { space: "2".into(), ..near.clone() }).is_none());
    }

    #[test]
    fn it_begins_as_the_screen_was_and_ends_unseen() {
        let f = Flight { area: AREA, from: AREA, to: Rect::new(100, 200, 301, 407) };
        assert_eq!((f.at(0.0), f.at(1.0), f.at(7.0)), ((AREA, 255), (f.to, 0), (f.to, 0)));
        assert_eq!(f.at(0.5).1, 255);
    }
}
