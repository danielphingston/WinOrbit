//! The things on the map and the data they are built from.
use std::sync::Arc;

use orbit_core::{Spring, SpringRect, Target, R};

use crate::data::files::Recent;
use crate::data::loader::{App, ImgSrc};
use crate::data::steam::{Game, Library};
use crate::sys::windows::Win;
use super::Fill;

/// Identity of anything that can be pointed at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Thing {
    Hub,
    Cluster(Arc<str>),
    Window(isize),
    App(Arc<str>),
    Folder(Arc<str>),
    File(Arc<str>),
    Game(u32),
    /// A group of games.
    Shelf(Arc<str>),
    Link(Target),
    /// An app that lives beside home, by its launch command.
    Dock(Arc<str>),
}

#[derive(Clone)]
pub enum Body {
    Window(Win),
    App { runs: u32, running: Option<isize> },
    Folder,
    File { size: u64 },
    Game(Game),
    Link,
}

#[derive(Clone)]
pub struct Spec {
    pub thing: Thing,
    pub title: String,
    pub sub: String,
    pub icon: Option<ImgSrc>,
    pub body: Body,
    /// Shelf it stands on. A game can be on several.
    pub shelf: Option<Arc<str>>,
}

pub struct Item {
    pub spec: Spec,
    pub place: SpringRect,
    pub goal: R,
    pub show: Spring,
    pub(super) delay: f64,
    pub(super) leaving: bool,
    /// 1 when it matches the palette query, fading to 0 when it does not.
    pub lit: Spring,
    pub lit_goal: f64,
}

/// A titled group inside a cluster.
pub struct Shelf {
    pub id: Arc<str>,
    pub title: String,
    pub count: usize,
    pub place: SpringRect,
    pub goal: R,
}

pub struct Cluster {
    pub id: Arc<str>,
    pub title: String,
    pub note: String,
    pub hint: &'static str,
    pub fill: Fill,
    pub place: SpringRect,
    pub goal: R,
    pub shelves: Vec<Shelf>,
    pub items: Vec<Item>,
}

#[derive(Default)]
pub struct Sources {
    pub windows: Vec<Win>,
    pub apps: Vec<App>,
    pub library: Library,
    pub recents: Vec<Recent>,
}
