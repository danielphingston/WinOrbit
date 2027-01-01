//! What can be done in the viewer.
use crate::data::album::Filter;

#[derive(Debug, Clone, PartialEq)]
pub enum PhotoAct {
    Prev,
    Next,
    Close,
    OpenExternal,
    /// Beside the picture, and on it.
    Backdrop,
    Body,
    /// The nth of those that are shown.
    Show(usize),
    Library,
    Filter(Filter),
    Star,
    Turn,
    Slideshow,
    Info,
    /// Plays the video or lets it rest.
    Play,
    Mute,
    /// To the place in the video under the pointer.
    Seek,
    /// Puts the file on the clipboard.
    Copy,
    /// The number of a page is typed, and then it goes there or not.
    AskPage,
    GoToPage,
    NoPage,
}
