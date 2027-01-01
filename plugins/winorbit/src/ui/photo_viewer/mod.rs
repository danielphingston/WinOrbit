//! The viewer: photos, videos, PDF and text files of a folder, one at a time or as a grid by month.
//!
//! It never changes a file. What the user says about one, a star or a quarter turn, is kept in [`Marks`].
mod act;
mod ask;
mod chrome;
mod film;
mod library;
mod motion;
mod stage;
mod state;

use std::collections::HashMap;
use std::sync::Arc;

use orbit_core::gallery::{groups, Group};
use orbit_core::{Marks, Spring, Stage, R, V2};

use crate::data::album::{self, Album, Facts, Filter, Kind, Media};
pub use act::PhotoAct;
use film::Film;
use library::Scroll;
use motion::Hold;

/// Seconds without a move until the controls fade away.
const AWAKE: f64 = 2.8;
/// Seconds a picture is seen in a slideshow.
const SLIDE: f64 = 5.0;

#[derive(Default)]
pub struct PhotoViewer {
    pub open: bool,
    pub show: Spring,
    dir: Arc<str>,
    all: Vec<Media>,
    /// Those of `all` that the filter lets through.
    pub items: Vec<Media>,
    pub index: usize,
    pub filter: Filter,
    /// Loaded when the viewer is first opened.
    pub marks: Option<Marks>,
    pub stage: Stage,
    /// How far the picture is moved aside while swiping, in pixels.
    slide: Spring,
    /// How far it is pulled up or down at the same time.
    pull: Spring,
    /// The card on the map it grows out of and shrinks back into.
    from: Option<R>,
    /// The grid instead of a single picture.
    pub grid: bool,
    grid_k: Spring,
    groups: Vec<Group>,
    scroll: Scroll,
    /// How wide a picture in the grid is about, in logical pixels.
    cell: f64,
    /// The controls are hidden so that the picture has the whole screen.
    pub bare: bool,
    bare_k: Spring,
    /// When it was opened, when something last moved, and how much of the controls is seen.
    opened: f64,
    woken: f64,
    chrome: Spring,
    /// The picture in the middle of the film strip.
    strip: Spring,
    pub info: bool,
    info_k: Spring,
    /// When the slideshow goes on, while it runs.
    pub next_slide: Option<f64>,
    /// The picture that the current one is fading in over, and since when.
    under: Option<(Media, f64)>,
    /// Degrees left to turn.
    turn: Spring,
    /// The sizes of the pages of PDF files. Empty if one cannot be read.
    pages: HashMap<Arc<str>, Vec<(f32, f32)>>,
    facts: HashMap<Arc<str>, Facts>,
    /// The file that was last asked about.
    asked: Option<Arc<str>>,
    /// It was opened from the grid, so the way back leads there.
    pub via_grid: bool,
    /// The button in the middle, for files that can only be opened elsewhere.
    open_button: Option<R>,
    film: Option<Film>,
    pub muted: bool,
    /// The number of a page, while it is typed.
    page: Option<String>,
    hold: Option<Hold>,
    /// How fast the finger moves, in pixels per second.
    pace: V2,
    now: f64,
}

impl PhotoViewer {
    /// Shows a file. The rest of its folder arrives later, see [`Self::arrived`]. Returns that folder if it has to be read.
    pub fn open_path(&mut self, path: &str, from: Option<R>, now: f64) -> Option<Arc<str>> {
        let one = album::single(path)?;
        let marks = self.marks.take().or_else(|| Some(crate::store::marks()));
        *self = Self { show: self.show, marks, cell: 170.0, from, now, opened: now, woken: now, ..Self::default() };
        self.dir = path.rsplit_once('\\').map_or("", |p| p.0).into();
        self.items = vec![one.clone()];
        self.all = vec![one];
        self.open = true;
        self.look();
        (!self.dir.is_empty()).then(|| self.dir.clone())
    }

    /// Shows a whole folder as a grid.
    pub fn open_folder(&mut self, dir: &Arc<str>, from: Option<R>, now: f64) {
        let marks = self.marks.take().or_else(|| Some(crate::store::marks()));
        *self = Self { show: self.show, marks, cell: 170.0, from, now, opened: now, woken: now, ..Self::default() };
        (self.dir, self.open, self.grid, self.grid_k) = (dir.clone(), true, true, Spring::at(1.0));
        self.via_grid = true;
    }

    pub fn close(&mut self) {
        (self.open, self.hold, self.next_slide, self.under, self.film, self.page) = (false, None, None, None, None, None);
    }

    pub fn visible(&self) -> bool {
        self.open || self.show.x > 0.01
    }

    pub fn current(&self) -> Option<&Media> {
        self.items.get(self.index)
    }

    /// The folder has been read.
    pub fn arrived(&mut self, a: Album) {
        if a.dir != self.dir || a.media.is_empty() && !self.grid {
            return;
        }
        let first = self.all.len() <= 1 && !self.grid;
        self.all = a.media;
        if let (true, Some(m)) = (first, self.current()) {
            self.filter = Filter::for_first(m.kind, &self.all);
        }
        self.sift();
        self.strip = Spring::at(self.index as f64);
    }

    pub fn paged(&mut self, path: Arc<str>, pages: Vec<(f32, f32)>) {
        if self.current().is_some_and(|m| m.path == path) {
            self.stage.clear(); // it is as long as all of them now
        }
        self.pages.insert(path, pages);
    }

    pub fn learned(&mut self, f: Facts) {
        if self.facts.len() > 300 {
            self.facts.clear();
        }
        self.facts.insert(f.path.clone(), f);
    }

    fn mark(&self, path: &str) -> orbit_core::marks::Mark {
        self.marks.as_ref().map(|m| m.of(path)).unwrap_or_default()
    }

    /// Applies the filter and stays with the current file, or goes to the nearest one that is left.
    fn sift(&mut self) {
        let now = self.current().cloned();
        let at = |list: &[Media], m: &Media| list.iter().position(|x| x.path.eq_ignore_ascii_case(&m.path));
        self.items = self.all.iter().filter(|m| self.filter.takes(m.kind, self.mark(&m.path).star)).cloned().collect();
        self.groups = groups(self.items.iter().map(|m| m.at));
        let was = now.as_ref().and_then(|m| at(&self.all, m));
        self.index = match now.as_ref().and_then(|m| at(&self.items, m)) {
            Some(i) => i,
            None => was.map_or(0, |w| self.all[..w].iter().filter(|m| self.filter.takes(m.kind, self.mark(&m.path).star)).count())
                .min(self.items.len().saturating_sub(1)),
        };
        if now.map(|m| m.path) != self.current().map(|m| m.path.clone()) {
            self.look();
        }
    }

    pub fn set_filter(&mut self, f: Filter) {
        self.filter = f;
        self.sift();
        self.scroll = Scroll::default();
        self.strip = Spring::at(self.index as f64);
    }

    /// How many there are of a kind.
    fn count(&self, f: Filter) -> usize {
        self.all.iter().filter(|m| f.takes(m.kind, self.mark(&m.path).star)).count()
    }

    /// Another file is in front.
    fn look(&mut self) {
        self.stage.clear();
        self.turn = Spring::at(0.0);
        self.pull = Spring::at(0.0);
    }

    /// Goes to another file. The last ones are ends: a list that starts over leaves nobody knowing where they are.
    pub fn step(&mut self, by: isize, width: f64) -> bool {
        let to = self.index as isize + by;
        if to < 0 || to >= self.items.len() as isize {
            // It gives a little and comes back.
            self.slide.v = -(by.signum() as f64) * width * 1.1;
            return false;
        }
        self.index = to as usize;
        self.look();
        self.slide = Spring::at(self.slide.x + by.signum() as f64 * width * 0.3);
        self.pause();
        true
    }

    pub fn jump(&mut self, to: usize) {
        if to < self.items.len() && to != self.index {
            self.index = to;
            self.look();
            self.pause();
        }
    }

    /// Starts or ends the slideshow.
    pub fn play(&mut self) {
        if self.next_slide.take().is_none() {
            (self.next_slide, self.bare, self.grid, self.info) = (Some(self.now + SLIDE), true, false, false);
        } else {
            (self.under, self.bare) = (None, false);
        }
    }

    pub fn star(&mut self) -> Option<bool> {
        let path = self.current()?.path.clone();
        let on = self.marks.as_mut()?.star(&path);
        if self.filter == Filter::Stars && !self.grid {
            self.sift();
        }
        Some(on)
    }

    /// Turns the picture on the screen by quarters. The file stays as it is.
    pub fn turn(&mut self, quarters: i32) {
        let Some(m) = self.current().filter(|m| m.kind == Kind::Photo).map(|m| m.path.clone()) else { return };
        if let Some(marks) = self.marks.as_mut() {
            marks.turn(&m, quarters);
            self.turn.x -= quarters as f64 * 90.0;
            self.stage.clear();
        }
    }

    /// Only just opened, or on its way into the grid or out of it.
    pub fn changing(&self) -> bool {
        self.grid_k.x != self.grid as u8 as f64 || self.now - self.opened < 0.5
    }

    /// Sends the controls away, so that the picture has the whole screen, or brings them back.
    pub fn toggle_controls(&mut self) {
        self.pause();
        if self.bare || self.now > self.woken + AWAKE {
            (self.bare, self.woken) = (false, self.now);
        } else {
            (self.bare, self.info, self.woken) = (true, false, f64::MIN);
        }
    }

    /// Something moved, so the controls are wanted.
    pub fn wake(&mut self) {
        self.woken = self.now;
    }

    /// The grid, or back to the picture.
    pub fn toggle_grid(&mut self) {
        if self.grid && self.items.is_empty() {
            return;
        }
        self.grid = !self.grid;
        self.via_grid |= self.grid;
        self.pause();
        (self.bare, self.info) = (false, false);
        self.scroll.show_current = self.grid;
        self.stage.reset();
        self.strip = Spring::at(self.index as f64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewer(names: &[&str]) -> PhotoViewer {
        let media = |n: &&str| album::single(&format!(r"C:\p\{n}")).unwrap();
        let mut v = PhotoViewer { marks: Some(Marks::default()), ..Default::default() };
        v.open_path(r"C:\p\b.jpg", None, 0.0);
        v.arrived(Album { dir: r"C:\p".into(), media: names.iter().map(media).collect() });
        v
    }

    fn name(v: &PhotoViewer) -> String {
        v.current().map_or("-".into(), |m| m.name().into())
    }

    #[test]
    fn the_folder_arrives_around_the_open_file() {
        let mut v = viewer(&["a.jpg", "b.jpg", "c.mp4"]);
        assert_eq!((name(&v).as_str(), v.items.len(), v.filter), ("b.jpg", 3, Filter::All));
        assert!(v.step(1, 1000.0) && !v.step(1, 1000.0));
        assert_eq!(name(&v), "c.mp4");
        // One that was asked for before another file was opened.
        v.arrived(Album { dir: r"C:\other".into(), media: vec![] });
        assert_eq!(v.items.len(), 3);
    }

    #[test]
    fn filters_stay_with_the_file_or_go_near() {
        let mut v = viewer(&["a.jpg", "b.jpg", "c.pdf", "d.mp4", "e.jpg"]);
        v.set_filter(Filter::Photos);
        assert_eq!((name(&v).as_str(), v.items.len()), ("b.jpg", 3));
        v.set_filter(Filter::Videos);
        assert_eq!(name(&v), "d.mp4");
        v.set_filter(Filter::Stars);
        assert!(v.items.is_empty() && v.current().is_none() && v.star().is_none());
        v.set_filter(Filter::All);
        assert_eq!((v.items.len(), v.star(), v.count(Filter::Stars)), (5, Some(true), 1));
    }

    #[test]
    fn a_digit_over_a_document_begins_the_number_of_a_page() {
        let mut v = viewer(&["a.jpg", "b.jpg", "c.pdf"]);
        assert!(!v.typed('3') && !v.asks());
        v.set_filter(Filter::Documents);
        v.paged(r"C:\p\c.pdf".into(), vec![(1.0, 1.0); 20]);
        assert!(v.typed('1') && v.typed('2') && !v.typed('x'));
        assert_eq!(v.page.as_deref(), Some("12"));
        v.no_page();
        assert!(!v.asks());
    }

    #[test]
    fn a_slideshow_ends_when_the_user_takes_over() {
        let mut v = viewer(&["a.jpg", "b.jpg", "e.jpg"]);
        v.play();
        assert!(v.next_slide.is_some() && v.bare);
        v.step(1, 1000.0);
        assert!(v.next_slide.is_none());
        v.play();
        v.play();
        assert!(v.next_slide.is_none() && !v.bare);
    }
}
