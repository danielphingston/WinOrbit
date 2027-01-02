//! What the screen should look like: the outcome of every change to the model.
use super::arrange::{Layout, Strip};
use super::geom::Rect;
use super::model::{Model, SCRATCHPAD, Space};
use super::monitors::Monitor;
use super::tree::Win;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub win: Win,
    /// The visible frame, without the border around it.
    pub rect: Rect,
    /// Width in pixels and colour (0xRRGGBB). Width 0: none.
    pub border: (i32, u32),
    pub floating: bool,
    /// It fills the screen by itself: only shown and hidden, never moved.
    pub whole: bool,
    /// Lives on a non-tiled desktop workspace (or fills the screen): shown/hidden with the workspace, never moved or bordered.
    pub free: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IconTile {
    pub rect: Rect,
    pub wins: Vec<(Win, Rect)>,
    pub border: (i32, u32),
}

#[derive(Debug, Default)]
pub struct Plan {
    pub show: Vec<Placed>,
    /// The titles of tabs. Each strip belongs right above the tile of its tab that is seen.
    pub strips: Vec<Strip>,
    pub hide: Vec<Win>,
    /// The tiles with icons of windows there is no room for.
    pub icons: Vec<IconTile>,
    /// The tiles that will be seen on the workspaces that are not shown now.
    pub later: Vec<Placed>,
    /// The windows that are tabs or icons, on all workspaces: with the place of the title or icon, and whether it is a tab in front.
    pub titles: Vec<(Win, Rect, bool)>,
    pub focus: Option<Win>,
}

/// The height of a title in a strip, at 100 %.
const TITLE: i32 = 24;

/// With more windows than there is room for, some are larger than their tile. They then lie over others, but never go over the
/// edge of the screen.
fn on_screen(r: Rect, least: [i32; 2], area: Rect) -> Rect {
    let (w, h) = (r.w.max(least[0]), r.h.max(least[1]));
    Rect::new(r.x.min(area.right() - w).max(area.x), r.y.min(area.bottom() - h).max(area.y), w, h)
}

impl Model {
    fn alone(&self, s: &Space) -> bool {
        s.tree.seen().len() == 1
    }

    /// The width of the border around the tiles.
    fn tile_border(&self, s: &Space, m: &Monitor) -> i32 {
        if self.look.smart_borders && self.alone(s) { 0 } else { m.px(self.look.border) }
    }

    /// The room for the tiles of a workspace, and the gap between them.
    fn area(&self, name: &str, s: &Space) -> (Rect, i32) {
        let m = &self.monitors[s.monitor];
        let none = self.look.smart_gaps && self.alone(s);
        let (inner, outer) = if none { (0, 0) } else { (m.px(self.look.inner), m.px(self.look.outer)) };
        (m.work_for(name).inset(inner + outer), inner)
    }

    /// Where the tiles of a workspace are, their borders included.
    pub(super) fn layout(&self, name: &str, s: &Space) -> Layout {
        let m = &self.monitors[s.monitor];
        let (area, gap) = self.area(name, s);
        let border = self.tile_border(s, m);
        let min = |w: Win| self.wins.get(&w).map_or([0, 0], |k| k.min.map(|v| if v > 0 { v + 2 * border } else { 0 }));
        s.tree.arrange(area, gap, m.px(TITLE), &min)
    }

    pub fn plan(&self) -> Plan {
        let mut plan = Plan { focus: self.focused_window(), ..Plan::default() };
        let colour = |w: Win| if plan.focus == Some(w) { self.look.focused } else { self.look.unfocused };
        for (name, s) in &self.spaces {
            let m = &self.monitors[s.monitor];
            let border = self.tile_border(s, m);
            let mut layout = self.layout(name, s);
            if let Some(w) = s.full.filter(|f| layout.icons.iter().any(|i| i.wins.iter().any(|w| w.0 == *f))) {
                layout.wins.push((w, m.full));
            }
            for t in layout.strips.iter().flat_map(|s| &s.tabs).filter(|_| s.full.is_none()) {
                plan.titles.extend(t.all.iter().filter(|&&w| !t.on || w == t.win).map(|&w| (w, t.rect, t.on)));
            }
            if s.full.is_none() {
                plan.titles.extend(layout.icons.iter().flat_map(|i| &i.wins).map(|&(w, r)| (w, r, false)));
            }
            let place = |(win, r): (Win, Rect)| {
                let least = self.wins.get(&win).map_or([0, 0], |k| k.min);
                Placed { win, rect: on_screen(r.inset(border), least, self.area(name, s).0.inset(border)), border: (border, colour(win)), floating: false, whole: false, free: false }
            };
            if m.shown != *name {
                plan.hide.extend(s.windows());
                if name != SCRATCHPAD {
                    plan.later.extend(layout.wins.into_iter().filter(|w| Some(w.0) != s.full).map(place));
                }
                continue;
            }
            plan.hide.extend(s.tree.windows().into_iter().filter(|&w| !layout.wins.iter().any(|t| t.0 == w)));
            if s.full.is_none() {
                plan.strips.extend(layout.strips);
                // the focus is with the icons if no window has it
                let on = |id| self.at == s.monitor && plan.focus.is_none() && s.tree.leads_into(id);
                plan.icons.extend(layout.icons.into_iter().map(|i| {
                    let colour = if on(i.id) { self.look.focused } else { self.look.unfocused };
                    IconTile { rect: i.rect, wins: i.wins, border: (m.px(self.look.border.max(1)), colour) }
                }));
            }
            plan.show.extend(layout.wins.into_iter().map(place));
            let desktop = self.is_desktop(name);
            for &win in &s.floating {
                let rect = self.wins.get(&win).map_or(m.work, |k| k.rect);
                let whole = self.whole(win);
                let free = whole || desktop;
                let border = if free { 0 } else { m.px(self.look.floating_border) };
                plan.show.push(Placed { win, rect, border: (border, colour(win)), floating: true, whole, free });
            }
            if let Some(p) = plan.show.iter_mut().find(|p| Some(p.win) == s.full) {
                (p.rect, p.border.0) = (m.full, 0);
            }
        }
        plan
    }
}
