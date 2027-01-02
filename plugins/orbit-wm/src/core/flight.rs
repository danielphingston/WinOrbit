//! From one zoom to the next: a group of tiles opens over the others, or closes again. Pictures of its tiles move to their new
//! places. What is in them keeps its size, since programs lay out pages anew instead of stretching them.
use std::collections::BTreeMap;

use super::geom::Rect;
use super::model::Model;
use super::tree::{Id, Kind};

/// What moves as one: a window, tabs with their titles, or a tile with icons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    pub id: Id,
    /// Icons stay in the middle. Everything else begins at the top left.
    pub icons: bool,
}

/// Where everything was on a workspace at one time.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    space: String,
    zoom: Id,
    /// The whole room for tiles.
    pub area: Rect,
    /// Each part of the tree that is seen. What is in a tile with icons is where that is.
    places: BTreeMap<Id, Rect>,
    tiles: Vec<Tile>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Flight {
    /// No more than this part of the screen is covered.
    pub area: Rect,
    /// The group opens over what was there. Otherwise it closes, and the windows around it are there already.
    pub opens: bool,
    group: Id,
    /// From where to where each part of the group goes, the group itself too.
    moves: BTreeMap<Id, (Rect, Rect)>,
    pub tiles: Vec<Tile>,
}

impl Model {
    /// What is seen now on the workspace in use. None while one window has the whole screen.
    pub fn scene(&self) -> Option<Scene> {
        let here = self.here();
        let s = self.spaces.get(here).filter(|s| s.full.is_none())?;
        let layout = self.layout(here, s);
        let place = |id: Id| layout.place(id).or_else(|| layout.icons.iter().find(|i| s.tree.holds(i.id, id)).map(|i| i.rect));
        let (mut tiles, mut next) = (vec![], vec![s.tree.zoom]);
        while let Some(id) = next.pop() {
            let icons = layout.icons.iter().any(|i| i.id == id);
            match s.tree.nodes.get(&id).map(|n| &n.kind) {
                Some(Kind::Split { tabs: None, kids, .. }) if !icons => next.extend(kids),
                Some(_) => tiles.push(Tile { id, icons }),
                None => {}
            }
        }
        Some(Scene {
            space: here.to_string(),
            zoom: s.tree.zoom,
            area: self.monitors[s.monitor].work_for(here),
            places: s.tree.nodes.keys().filter_map(|&id| Some((id, place(id)?))).collect(),
            tiles,
        })
    }
}

impl Scene {
    /// The way from here to `next`. None if that is no zoom in or out.
    pub fn fly(&self, next: &Scene) -> Option<Flight> {
        if (&self.space, self.area) != (&next.space, next.area) || self.zoom == next.zoom {
            return None;
        }
        let opens = self.places.contains_key(&next.zoom);
        let group = if opens { next.zoom } else { self.zoom };
        let moves: BTreeMap<_, _> = self.places.iter().filter_map(|(&id, &r)| Some((id, (r, *next.places.get(&id)?)))).collect();
        moves.get(&group)?;
        let mut tiles: Vec<Tile> = self.tiles.iter().copied().filter(|t| moves.contains_key(&t.id)).collect();
        if tiles.is_empty() {
            tiles.push(Tile { id: group, icons: true }); // it was among the icons of a larger group
        }
        Some(Flight { area: self.area, opens, group, moves, tiles })
    }
}

impl Flight {
    fn at(&self, id: Id, t: f64) -> Option<Rect> {
        let (a, b) = self.moves.get(&id)?;
        let k = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3); // fast at first, so that it feels like an answer
        let mix = |a: i32, b: i32| a + ((b - a) as f64 * k).round() as i32;
        let (x, y) = (mix(a.x, b.x), mix(a.y, b.y));
        Some(Rect::new(x, y, (mix(a.right(), b.right()) - x).max(1), (mix(a.bottom(), b.bottom()) - y).max(1)))
    }

    /// Where a tile is after the part `t` of the way.
    pub fn tile(&self, tile: Tile, t: f64) -> Rect {
        self.at(tile.id, t).unwrap_or_default()
    }

    /// The room that the tiles of the group share.
    pub fn room(&self, t: f64) -> Rect {
        self.at(self.group, t).unwrap_or_default()
    }

    /// How much of it all is seen. Until it begins to fade, programs can draw themselves at their new size.
    pub fn alpha(&self, t: f64) -> u8 {
        (((1.0 - t.clamp(0.0, 1.0)) / 0.2).min(1.0) * 255.0) as u8
    }

    /// Begins where `other` is after the part `t` of its way.
    pub fn take_over(&mut self, other: &Flight, t: f64) {
        for (&id, way) in &mut self.moves {
            way.0 = other.at(id, t).unwrap_or(way.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 0, w: 1000, h: 800 };
    const LEFT: Rect = Rect { x: 0, y: 0, w: 500, h: 800 };
    const RIGHT: Rect = Rect { x: 500, y: 0, w: 500, h: 800 };

    fn scene(zoom: Id, places: &[(Id, Rect)], tiles: &[Id]) -> Scene {
        let tiles = tiles.iter().map(|&id| Tile { id, icons: false }).collect();
        Scene { space: "1".into(), zoom, area: AREA, places: places.iter().copied().collect(), tiles }
    }

    fn both() -> (Scene, Scene) {
        let top = |w| Rect::new(1000 - w, 0, w, 400);
        let far = scene(1, &[(1, AREA), (2, LEFT), (3, RIGHT), (4, top(500))], &[2, 4]);
        (far, scene(3, &[(3, AREA), (4, top(1000))], &[4]))
    }

    #[test]
    fn a_group_opens_from_its_tile_and_closes_again() {
        let (far, near) = both();
        let (open, close) = (far.fly(&near).unwrap(), near.fly(&far).unwrap());
        assert_eq!((open.opens, open.room(0.0), open.room(1.0)), (true, RIGHT, AREA));
        assert_eq!((close.opens, close.room(0.0), close.room(1.0)), (false, AREA, RIGHT));
        // the window beside it stays where it is
        assert_eq!(open.tiles, [Tile { id: 4, icons: false }]);
        assert_eq!((open.alpha(0.5), open.alpha(1.0)), (255, 0));
        assert!(far.fly(&far).is_none());
        assert!(far.fly(&Scene { space: "2".into(), ..near }).is_none());
    }

    #[test]
    fn a_quick_change_of_mind_goes_on_from_where_things_are() {
        let (far, near) = both();
        let (open, mut close) = (far.fly(&near).unwrap(), near.fly(&far).unwrap());
        close.take_over(&open, 0.3);
        assert_eq!(close.room(0.0), open.room(0.3));
        assert_eq!(close.tile(close.tiles[0], 0.0), open.tile(open.tiles[0], 0.3));
        assert_eq!(close.room(1.0), RIGHT);
    }

    #[test]
    fn a_group_inside_a_tile_with_icons_comes_out_of_it() {
        let far = scene(1, &[(1, AREA), (3, RIGHT), (4, RIGHT)], &[3]);
        let f = far.fly(&scene(4, &[(4, AREA)], &[4])).unwrap();
        assert_eq!((f.tiles.clone(), f.room(0.0)), (vec![Tile { id: 4, icons: true }], RIGHT));
    }
}
