//! Text files shown inside cards: which part is loaded and how far each one is scrolled.
use std::collections::HashMap;
use std::sync::Arc;

use orbit_core::{R, V2};

use crate::data::loader::{Job, Loader};
use crate::data::text::Chunk;

/// Rows left before the end of what is loaded when more is asked for.
const MARGIN: usize = 120;

#[derive(Default)]
pub struct Page {
    pub chunk: Option<Chunk>,
    /// Being read right now.
    loading: bool,
    asked: f64,
    /// Where the topmost row begins in the file, and how much of that row is scrolled away.
    top: u64,
    part: f64,
    /// Rows still to glide.
    glide: f64,
    /// A place to jump to as soon as it has been read.
    want: Option<u64>,
    /// When and where it was last drawn, the rows that fit, and whether the wheel scrolls it.
    seen: f64,
    pub area: R,
    pub fit: f64,
    pub large: bool,
    pub bar: Option<R>,
}

impl Page {
    /// Position of the top edge, in rows of the chunk.
    pub fn row(&self) -> f64 {
        let Some(c) = &self.chunk else { return 0.0 };
        c.rows.partition_point(|&r| r <= self.top).saturating_sub(1) as f64 + self.part
    }

    /// The furthest it scrolls within the chunk.
    fn end(&self) -> f64 {
        self.chunk.as_ref().map_or(0.0, |c| (c.rows.len() as f64 - if c.last { self.fit } else { 1.0 }).max(0.0))
    }

    fn put(&mut self, row: f64) {
        let row = row.clamp(0.0, self.end());
        if let Some(c) = &self.chunk {
            self.top = c.rows.get(row as usize).copied().unwrap_or(0);
            self.part = row.fract();
        }
    }

    pub fn overflows(&self) -> bool {
        self.chunk.as_ref().is_some_and(|c| !c.first || !c.last || c.rows.len() as f64 > self.fit)
    }

    /// Whether there is anything left in this direction.
    fn can(&self, rows: f64) -> bool {
        let Some(c) = &self.chunk else { return false };
        if rows < 0.0 { !c.first || self.row() > 0.01 } else { !c.last || self.row() < self.end() - 0.01 }
    }

    /// Top edge and height of the visible part, as shares of the file.
    pub fn span(&self) -> (f64, f64) {
        let Some(c) = &self.chunk else { return (0.0, 1.0) };
        let size = c.size.max(1) as f64;
        let bottom = c.rows.get((self.row() + self.fit) as usize).copied().unwrap_or(c.size);
        let shown = bottom.saturating_sub(self.top) as f64 / size;
        (self.want.unwrap_or(self.top) as f64 / size, shown.clamp(0.0, 1.0))
    }

    fn jump(&mut self, to: u64) {
        self.glide = 0.0;
        self.want = Some(to);
        self.arrive();
    }

    /// Goes to the wanted place if it is loaded.
    fn arrive(&mut self) {
        let (Some(to), Some(c)) = (self.want, &self.chunk) else { return };
        let inside = (c.first || c.rows.first().is_some_and(|&r| r <= to)) && (c.last || c.rows.last().is_some_and(|&r| to < r));
        if inside {
            (self.top, self.part, self.want) = (to, 0.0, None);
            self.put(self.row());
        }
    }

    /// Where to read next, if what is loaded runs out.
    fn missing(&self) -> Option<u64> {
        let Some(c) = &self.chunk else { return None };
        let i = self.row() as usize;
        let short = (!c.first && i < MARGIN) || (!c.last && i + self.fit as usize + MARGIN > c.rows.len());
        self.want.or((self.large && short).then_some(self.top))
    }

    fn step(&mut self, dt: f64) -> bool {
        if self.glide.abs() < 0.01 {
            self.glide = 0.0;
            return false;
        }
        let d = self.glide * (1.0 - (-dt * 17.0).exp());
        let (before, to) = (self.row(), self.row() + d);
        self.put(to);
        let done = self.row() - before;
        self.glide -= done;
        if (done - d).abs() < 1e-6 {
            return true;
        }
        if !self.can(d) {
            self.glide = 0.0; // the beginning or the end of the file
        }
        false // or goes on when more has been read
    }
}

#[derive(Default)]
pub struct Reader {
    pages: HashMap<Arc<str>, Page>,
    /// When the last frame was drawn. The clock has moved on by the time the wheel turns.
    pub drawn: f64,
}

impl Reader {
    /// The page of a file that is being drawn. Follows changes to the file every few seconds.
    pub fn page(&mut self, path: &Arc<str>, loader: &Loader, now: f64) -> &mut Page {
        if self.pages.len() > 24 {
            self.pages.retain(|_, p| now - p.seen < 30.0 || p.loading);
        }
        let p = self.pages.entry(path.clone()).or_insert_with(|| Page { asked: f64::MIN, ..Default::default() });
        p.seen = now;
        let next = p.missing().or((now - p.asked > 4.0).then_some(p.top));
        if let (Some(at), false) = (next, p.loading) {
            (p.loading, p.asked) = (true, now);
            loader.request(Job::Text(path.clone(), at, !p.large));
        }
        p
    }

    /// Frees loaded text chunks while keeping each file's scroll position.
    pub fn drop_chunks(&mut self) {
        self.pages.retain(|_, p| {
            if !p.loading {
                p.chunk = None;
                p.want = None;
                p.asked = f64::MIN;
            }
            p.loading || p.top > 0
        });
    }

    pub fn accept(&mut self, path: Arc<str>, chunk: Option<Chunk>) {
        let p = self.pages.entry(path).or_default();
        p.loading = false;
        if chunk.is_none() {
            p.want = None;
        }
        p.chunk = chunk;
        p.arrive();
        p.put(p.row()); // the file may have become shorter
    }

    /// Glides every page. True while one moves.
    pub fn step(&mut self, dt: f64) -> bool {
        self.pages.values_mut().fold(false, |m, p| p.step(dt) | m)
    }

    /// The file whose text fills enough of the view to be read, if it is longer than its card.
    fn open(&self, at: impl Fn(&Page) -> bool) -> Option<&Arc<str>> {
        self.pages.iter().find(|(_, p)| p.seen == self.drawn && p.large && p.overflows() && at(p)).map(|(k, _)| k)
    }

    pub fn under(&self, p: V2) -> Option<Arc<str>> {
        self.open(|page| page.area.contains(p)).cloned()
    }

    pub fn bar_under(&self, p: V2) -> Option<Arc<str>> {
        self.open(|page| page.bar.is_some_and(|b| b.contains(p))).cloned()
    }

    pub fn current(&self) -> Option<Arc<str>> {
        self.open(|_| true).cloned()
    }

    /// Scrolls by rows. False if there is nothing left in that direction.
    pub fn scroll(&mut self, path: &Arc<str>, rows: f64) -> bool {
        let Some(p) = self.pages.get_mut(path).filter(|p| p.can(rows)) else { return false };
        if p.glide * rows < 0.0 {
            p.glide = 0.0;
        }
        p.glide = (p.glide + rows).clamp(-400.0, 400.0);
        true
    }

    /// Scrolls by pixels, against the direction of the finger.
    pub fn drag(&mut self, path: &Arc<str>, dy: f64) {
        let rows = self.pages.get(path).filter(|p| p.area.h > 0.0).map_or(0.0, |p| -dy * p.fit / p.area.h);
        self.scroll(path, rows);
    }

    pub fn scroll_pages(&mut self, path: &Arc<str>, pages: f64) {
        let fit = self.pages.get(path).map_or(0.0, |p| p.fit);
        self.scroll(path, pages * (fit - 2.0).max(1.0));
    }

    /// Goes to a share of the file, 0 to 1.
    pub fn jump(&mut self, path: &Arc<str>, share: f64) {
        if let Some(p) = self.pages.get_mut(path) {
            let size = p.chunk.as_ref().map_or(0, |c| c.size);
            p.jump((size as f64 * share.clamp(0.0, 1.0)) as u64);
        }
    }

    /// Puts the middle of the scroll bar's handle at this height.
    pub fn drag_bar(&mut self, path: &Arc<str>, y: f64) {
        if let Some((b, shown)) = self.pages.get(path).and_then(|p| Some((p.bar?, p.span().1))) {
            self.jump(path, (y - b.y) / b.h - shown / 2.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(first: u64, rows: u64, size: u64) -> Chunk {
        Chunk {
            size,
            rows: (first..first + rows).map(|r| r * 10).collect(),
            blocks: vec![],
            first: first == 0,
            last: (first + rows) * 10 >= size,
        }
    }

    fn reader(c: Chunk) -> (Reader, Arc<str>) {
        let (mut r, name): (Reader, Arc<str>) = (Reader::default(), "a.txt".into());
        r.accept(name.clone(), Some(c));
        let p = r.pages.get_mut(&name).unwrap();
        (p.fit, p.large) = (20.0, true);
        (r, name)
    }

    fn rest(r: &mut Reader) {
        while r.step(0.01) {}
    }

    #[test]
    fn scrolling_stops_at_both_ends() {
        let (mut r, n) = reader(chunk(0, 50, 500));
        assert!(!r.scroll(&n, -3.0) && r.scroll(&n, 3.0));
        rest(&mut r);
        assert!((r.pages[&n].row() - 3.0).abs() < 0.02);
        r.scroll(&n, 300.0);
        rest(&mut r);
        assert_eq!(r.pages[&n].row(), 30.0);
        assert!(!r.scroll(&n, 3.0));
    }

    #[test]
    fn only_text_of_the_last_frame_is_found() {
        let (mut r, n) = reader(chunk(0, 50, 500));
        r.pages.get_mut(&n).unwrap().seen = 7.0;
        r.drawn = 7.0;
        assert_eq!(r.current(), Some(n));
        r.drawn = 7.1;
        assert_eq!(r.current(), None);
    }

    #[test]
    fn scrolling_goes_on_when_more_has_been_read() {
        let (mut r, n) = reader(chunk(0, 200, 1 << 30));
        r.scroll(&n, 300.0);
        rest(&mut r);
        let p = &r.pages[&n];
        assert_eq!((p.row(), p.missing()), (199.0, Some(1990)));
        r.accept(n.clone(), Some(chunk(100, 900, 1 << 30)));
        rest(&mut r);
        assert!(r.pages[&n].top.abs_diff(3000) <= 10);
    }

    #[test]
    fn a_far_jump_waits_for_its_part_of_the_file() {
        let (mut r, n) = reader(chunk(0, 200, 1 << 30));
        r.jump(&n, 0.5);
        let half = 1 << 29;
        assert_eq!((r.pages[&n].top, r.pages[&n].missing()), (0, Some(half)));
        assert_eq!(r.pages[&n].span().0, 0.5);
        r.accept(n.clone(), Some(chunk(half / 10 - 400, 900, 1 << 30)));
        assert!(r.pages[&n].top.abs_diff(half) < 10 && r.pages[&n].want.is_none());
    }
}
