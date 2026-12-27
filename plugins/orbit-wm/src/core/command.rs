//! i3's commands, as they stand after a shortcut in the config file or on the command line.
use super::geom::{Axis, Dir};
pub use super::parse::{parse, parse_line, titles, unquote};
use super::rules::Criteria;
use super::tree::{Amount, Reshape};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Set {
    On,
    Off,
    Toggle,
}

impl Set {
    pub fn of(self, now: bool) -> bool {
        match self {
            Set::On => true,
            Set::Off => false,
            Set::Toggle => !now,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    Name(String),
    Next,
    Prev,
    /// The workspace shown before this one.
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Adjust {
    Set,
    Plus,
    Minus,
    Toggle,
}

/// `auto_split`: how a new window gets its place.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Split {
    /// In half of the tile with the focus, along its longer side.
    #[default]
    Half,
    /// The same, in the smaller part of a golden section.
    Golden,
    /// Next to the tile with the focus, as in i3.
    No,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zoom {
    In,
    Out,
    Off,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Focus(Dir),
    FocusParent,
    FocusChild,
    /// Between the tiles and the floating windows.
    FocusMode,
    /// In pixels for a floating window; a tile goes one place further.
    Move(Dir, i32),
    MoveTo(Where),
    /// Onto the scratchpad.
    Stash,
    /// Shows a window of the scratchpad, or hides it.
    Scratchpad,
    /// Not in i3: to the game that fills the screen, to the next one, and back.
    Games,
    /// Not in i3: opens the menu of the window under the pointer.
    Menu,
    Go(Where),
    /// Gives the window a name. `add`: next to those it has. `toggle`: or takes it away.
    Mark { name: String, add: bool, toggle: bool },
    Unmark(Option<String>),
    MoveToMark(String),
    SwapWithMark(String),
    /// With `[...]` in front: for all windows that fit, instead of the one with the focus.
    On(Criteria, Vec<Command>),
    /// Only behind `[...]`: goes to that window.
    FocusIt,
    Split(Option<Axis>),
    Layout(Reshape),
    Floating(Set),
    Fullscreen(Set),
    /// `either`: that side, or the opposite one if nothing lies there (`width` and `height`).
    Resize { dir: Dir, either: bool, px: i32, by: Amount },
    Gaps { outer: bool, how: Adjust, px: i32 },
    /// Not in i3: the split around the window fills the screen, then a smaller one, then the window alone.
    Zoom(Zoom),
    /// Not in i3: whether tiles keep the title bar that Windows gives them.
    Titles(Set),
    Mode(String),
    Kill,
    Exec(String),
    Reload,
    Exit,
    /// Not in i3: gives all windows back, and takes them again.
    Tiling(Set),
    Nop,
}
