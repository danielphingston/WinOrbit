//! From one zoom to the next: where each window comes from and goes to, as if a camera moved.
use std::collections::BTreeMap;

use super::geom::Rect;
use super::model::Model;
use super::plan::Plan;
use super::tree::{Id, Win};

/// What was seen of a workspace at one time.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    space: String,
    zoom: Id,
    /// The whole room for tiles.
    pub area: Rect,
    /// Each part of the tree that is seen. What is in a tile with icons is where that is.
    places: BTreeMap<Id, Rect>,
    /// With whether it floats.
    wins: Vec<(Win, Rect, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fade {
    Stay,
    In,
    Out,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flyer {
    pub win: Win,
    pub from: Rect,
    pub to: Rect,
    pub fade: Fade,
    /// Higher ones cover lower ones.
    pub layer: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Flight {
    /// The camera moves so that what filled `old` fills `new` in the end.
    old: Rect,
    new: Rect,
    pub flyers: Vec<Flyer>,
}

/// `r`, moved and scaled as `from` has to be to become `to`.
fn carried(r: Rect, from: Rect, to: Rect) -> Rect {
    let (kx, ky) = (to.w as f64 / from.w.max(1) as f64, to.h as f64 / from.h.max(1) as f64);
    let at = |v: i32, a: i32, k: f64, b: i32| b + ((v - a) as f64 * k).round() as i32;
    let (x, y) = (at(r.x, from.x, kx, to.x), at(r.y, from.y, ky, to.y));
    Rect::new(x, y, at(r.right(), from.x, kx, to.x) - x, at(r.bottom(), from.y, ky, to.y) - y)
}

impl Flight {
    /// How a tile with icons gets there: `old` and `new` are its places before and after, if it had one.
    pub fn tile(&self, win: Win, old: Option<Rect>, new: Option<Rect>) -> Option<Flyer> {
        let (from, to, fade) = match (old, new) {
            (Some(a), Some(b)) => (a, b, Fade::Stay),
            (Some(a), None) => (a, carried(a, self.old, self.new), Fade::Out),
            (None, Some(b)) => (carried(b, self.new, self.old), b, Fade::In),
            (None, None) => return None,
        };
        Some(Flyer { win, from, to, fade, layer: 0 })
    }
}

impl Model {
    /// What is seen now on the workspace in use. None while one window has the whole screen.
    pub fn scene(&self, plan: &Plan) -> Option<Scene> {
        let s = self.spaces.get(self.here()).filter(|s| s.full.is_none())?;
        let layout = self.layout(s);
        let place = |id: Id| layout.place(id).or_else(|| layout.icons.iter().find(|i| s.tree.holds(i.id, id)).map(|i| i.rect));
        let mine = |w: Win| s.floating.contains(&w) || layout.wins.iter().any(|t| t.0 == w);
        Some(Scene {
            space: self.here().to_string(),
            zoom: s.tree.zoom,
            area: self.monitors[s.monitor].work,
            places: s.tree.nodes.keys().filter_map(|&id| Some((id, place(id)?))).collect(),
            wins: plan.show.iter().filter(|p| mine(p.win)).map(|p| (p.win, p.rect, p.floating)).collect(),
        })
    }
}

impl Scene {
    /// The way from here to `next`. None if that is no zoom in or out.
    pub fn fly(&self, next: &Scene) -> Option<Flight> {
        if (&self.space, self.area) != (&next.space, next.area) || self.zoom == next.zoom {
            return None;
        }
        let (into, id) = if self.places.contains_key(&next.zoom) { (true, next.zoom) } else { (false, self.zoom) };
        let (old, new) = (*self.places.get(&id)?, *next.places.get(&id)?);
        let at = |all: &[(Win, Rect, bool)], win: Win| all.iter().find(|w| w.0 == win).map(|w| w.1);
        // the group is always above what is around it
        let (out, inwards) = if into { ((Fade::Stay, 1), (Fade::In, 3)) } else { ((Fade::Out, 3), (Fade::Stay, 1)) };
        let gone = self.wins.iter().filter(|w| at(&next.wins, w.0).is_none());
        let mut flyers: Vec<Flyer> = gone.map(|&(win, r, _)| Flyer { win, from: r, to: carried(r, old, new), fade: out.0, layer: out.1 }).collect();
        flyers.extend(next.wins.iter().map(|&(win, r, floats)| match at(&self.wins, win) {
            Some(from) => Flyer { win, from, to: r, fade: Fade::Stay, layer: if floats { 4 } else { 2 } },
            None => Flyer { win, from: carried(r, new, old), to: r, fade: inwards.0, layer: inwards.1 },
        }));
        flyers.sort_by_key(|f| f.layer);
        Some(Flight { old, new, flyers })
    }
}

impl Flyer {
    /// Where it is, and how much of it is seen, after the part `t` of the way.
    pub fn at(&self, t: f64) -> (Rect, u8) {
        let t = t.clamp(0.0, 1.0);
        let k = 1.0 - (1.0 - t).powi(3); // fast at first, so that it feels like an answer
        let mix = |a: i32, b: i32| a + ((b - a) as f64 * k).round() as i32;
        let (a, b) = (self.from, self.to);
        let (x, y) = (mix(a.x, b.x), mix(a.y, b.y));
        let alpha = match self.fade {
            Fade::Stay => 1.0,
            Fade::In => (k / 0.4).min(1.0),
            Fade::Out => ((1.0 - k) / 0.4).min(1.0),
        };
        (Rect::new(x, y, (mix(a.right(), b.right()) - x).max(1), (mix(a.bottom(), b.bottom()) - y).max(1)), (alpha * 255.0) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 0, w: 1000, h: 800 };

    fn scene(zoom: Id, places: &[(Id, Rect)], wins: &[(Win, Rect)]) -> Scene {
        Scene { space: "1".into(), zoom, area: AREA, places: places.iter().copied().collect(), wins: wins.iter().map(|w| (w.0, w.1, false)).collect() }
    }

    #[test]
    fn a_group_grows_out_of_its_tile_and_back() {
        let (left, right) = (Rect::new(0, 0, 500, 800), Rect::new(500, 0, 500, 800));
        let far = scene(1, &[(1, AREA), (2, left), (3, right), (4, right)], &[(10, left)]);
        let near = scene(3, &[(3, AREA), (4, Rect::new(0, 0, 1000, 400))], &[(11, Rect::new(0, 0, 1000, 400)), (12, Rect::new(0, 400, 1000, 400))]);
        let f = far.fly(&near).unwrap();
        // 10 leaves to the left, 11 and 12 come out of the right half
        assert_eq!(f.flyers.iter().map(|f| f.win).collect::<Vec<_>>(), [10, 11, 12]);
        assert_eq!((f.flyers[0].from, f.flyers[0].to), (left, Rect::new(-1000, 0, 1000, 800)));
        assert_eq!((f.flyers[1].from, f.flyers[1].to), (Rect::new(500, 0, 500, 400), Rect::new(0, 0, 1000, 400)));
        assert_eq!(f.tile(9, Some(right), None).unwrap().to, AREA);

        let back = near.fly(&far).unwrap();
        for a in &f.flyers {
            let b = back.flyers.iter().find(|b| b.win == a.win).unwrap();
            assert_eq!((a.from, a.to, a.layer), (b.to, b.from, b.layer));
        }
        assert_eq!(back.tile(9, None, Some(right)).unwrap().from, AREA);
        assert!(far.fly(&far).is_none());
        assert!(far.fly(&Scene { space: "2".into(), ..near.clone() }).is_none());
    }

    #[test]
    fn it_begins_and_ends_where_the_windows_are() {
        let f = Flyer { win: 1, from: Rect::new(3, 5, 7, 11), to: Rect::new(100, 200, 301, 407), fade: Fade::In, layer: 0 };
        assert_eq!((f.at(0.0), f.at(1.0), f.at(7.0)), ((f.from, 0), (f.to, 255), (f.to, 255)));
        assert_eq!(Flyer { fade: Fade::Out, ..f }.at(1.0).1, 0);
    }
}
