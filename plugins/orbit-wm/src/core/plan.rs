//! What the screen should look like: the outcome of every change to the model.
use super::arrange::{Layout, Strip};
use super::geom::Rect;
use super::model::{Model, Space};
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
}

#[derive(Debug, Default)]
pub struct Plan {
    pub show: Vec<Placed>,
    /// The titles of tabs. Each strip belongs right above the tile of its tab that is seen.
    pub strips: Vec<Strip>,
    pub hide: Vec<Win>,
    pub focus: Option<Win>,
}

/// The height of a title in a strip, at 100 %.
const TITLE: i32 = 24;

impl Model {
    fn alone(&self, s: &Space) -> bool {
        s.tree.seen().len() == 1
    }

    /// The width of the border around the tiles.
    fn tile_border(&self, s: &Space, m: &Monitor) -> i32 {
        if self.look.smart_borders && self.alone(s) { 0 } else { m.px(self.look.border) }
    }

    /// Where the tiles of a workspace are, their borders included.
    pub(super) fn layout(&self, s: &Space) -> Layout {
        let m = &self.monitors[s.monitor];
        let none = self.look.smart_gaps && self.alone(s);
        let (inner, outer) = if none { (0, 0) } else { (m.px(self.look.inner), m.px(self.look.outer)) };
        let border = self.tile_border(s, m);
        let min = |w: Win| self.wins.get(&w).map_or([0, 0], |k| k.min.map(|v| if v > 0 { v + 2 * border } else { 0 }));
        s.tree.arrange(m.work.inset(inner + outer), inner, m.px(TITLE), &min)
    }

    pub fn plan(&self) -> Plan {
        let mut plan = Plan { focus: self.focused_window(), ..Plan::default() };
        let colour = |w: Win| if plan.focus == Some(w) { self.look.focused } else { self.look.unfocused };
        for (name, s) in &self.spaces {
            let m = &self.monitors[s.monitor];
            if m.shown != *name {
                plan.hide.extend(s.windows());
                continue;
            }
            let seen = s.tree.seen();
            plan.hide.extend(s.tree.windows().into_iter().filter(|w| !seen.contains(w)));
            let border = self.tile_border(s, m);
            let layout = self.layout(s);
            if s.full.is_none() {
                plan.strips.extend(layout.strips);
            }
            for (win, r) in layout.wins {
                plan.show.push(Placed { win, rect: r.inset(border), border: (border, colour(win)), floating: false });
            }
            for &win in &s.floating {
                let rect = self.wins.get(&win).map_or(m.work, |k| k.rect);
                plan.show.push(Placed { win, rect, border: (m.px(self.look.floating_border), colour(win)), floating: true });
            }
            if let Some(p) = plan.show.iter_mut().find(|p| Some(p.win) == s.full) {
                (p.rect, p.border.0) = (m.full, 0);
            }
        }
        plan
    }
}
