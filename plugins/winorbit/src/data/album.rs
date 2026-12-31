//! What a folder holds that can be looked at in the viewer: photos, videos and documents.
use std::fs;
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use orbit_core::exif::{self, Exif};
use orbit_core::gallery::moment;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

use super::files::{self, has_ext};
use crate::sys::shell::{image_size, unix};
use crate::ui::bytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Photo,
    Video,
    Pdf,
    Text,
    /// Shown by the preview that Windows has of it, if any.
    Other,
}

impl Kind {
    pub fn is_document(self) -> bool {
        matches!(self, Kind::Pdf | Kind::Text | Kind::Other)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub path: Arc<str>,
    pub kind: Kind,
    /// When it was taken or changed, in seconds since 1970 of the local time.
    pub at: i64,
    pub size: u64,
}

impl Media {
    pub fn name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }
}

pub struct Album {
    pub dir: Arc<str>,
    /// The newest first.
    pub media: Vec<Media>,
}

/// What can only be known by opening a file.
pub struct Facts {
    pub path: Arc<str>,
    pub size: Option<(u32, u32)>,
    pub rows: Vec<(&'static str, String)>,
}

pub fn kind(path: &str) -> Option<Kind> {
    if files::is_viewable_photo(path) {
        Some(Kind::Photo)
    } else if has_ext(path, &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "3gp"]) {
        Some(Kind::Video)
    } else if has_ext(path, &["pdf"]) {
        Some(Kind::Pdf)
    } else if files::is_text(path) {
        Some(Kind::Text)
    } else if has_ext(path, &["doc", "docx", "rtf", "odt", "xls", "xlsx", "ods", "ppt", "pptx", "odp", "epub"]) {
        Some(Kind::Other)
    } else {
        None
    }
}

/// Seconds that the clock on the wall is ahead of universal time.
fn ahead() -> i64 {
    const SUMMER: u32 = 2;
    let mut z = TIME_ZONE_INFORMATION::default();
    let now = unsafe { GetTimeZoneInformation(&mut z) };
    -(z.Bias + if now == SUMMER { z.DaylightBias } else { z.StandardBias }) as i64 * 60
}

/// What the camera wrote, for JPEG files.
pub fn camera(path: &str) -> Option<Exif> {
    if !has_ext(path, &["jpg", "jpeg"]) {
        return None;
    }
    let mut head = vec![];
    fs::File::open(path).ok()?.take(128 << 10).read_to_end(&mut head).ok()?;
    exif::read(&head)
}

fn media(path: &Path, m: &fs::Metadata, ahead: i64) -> Option<Media> {
    let path = path.to_string_lossy();
    let kind = kind(&path)?;
    // A copied photo is changed when it was taken but created later, one from a scanner the other way round.
    let at = m.modified().map_or(0, unix).min(m.created().map_or(i64::MAX, unix)) + ahead;
    Some(Media { path: path.into(), kind, at, size: m.len() })
}

/// One file alone, until the rest of its folder has been read.
pub fn single(path: &str) -> Option<Media> {
    kind(path).map(|kind| Media { path: path.into(), kind, at: 0, size: 0 })
}

pub fn read(dir: Arc<str>) -> Album {
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    let ahead = ahead();
    let mut all: Vec<Media> = vec![];
    for e in fs::read_dir(&*dir).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        let hidden = e.file_name().as_encoded_bytes().starts_with(b".") || m.file_attributes() & HIDDEN_OR_SYSTEM != 0;
        if !hidden && !m.is_dir() {
            all.extend(media(&e.path(), &m, ahead));
        }
    }
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
    // Opening thousands of files on a slow drive must not take forever. The newest matter most.
    let deadline = Instant::now() + Duration::from_millis(2500);
    for m in all.iter_mut().filter(|m| m.kind == Kind::Photo).take_while(|_| Instant::now() < deadline) {
        if let Some(at) = camera(&m.path).and_then(|e| e.taken) {
            m.at = at;
        }
    }
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
    Album { dir, media: all }
}

/// Opens the file for what the list does not say.
pub fn facts(m: &Media) -> Facts {
    let mut size = (m.kind == Kind::Photo).then(|| image_size(&m.path)).flatten();
    let exif = camera(&m.path).unwrap_or_default();
    if exif.turn >= 5 {
        size = size.map(|(w, h)| (h, w));
    }
    let meta = fs::metadata(&*m.path).ok();
    let mut rows = vec![];
    if m.at > 0 {
        rows.push((if exif.taken.is_some() { "Taken" } else { "Changed" }, moment(m.at)));
    }
    if let Some((w, h)) = size {
        rows.push(("Dimensions", format!("{w} × {h}   {:.1} MP", w as f64 * h as f64 / 1e6)));
    }
    rows.push(("Size", bytes(meta.map_or(m.size, |m| m.len()))));
    if let Some(c) = exif.camera {
        rows.push(("Camera", c));
    }
    if !exif.settings.is_empty() {
        rows.push(("Settings", exif.settings.join("   ")));
    }
    rows.push(("Folder", m.path.rsplit_once('\\').map_or("", |p| p.0).to_string()));
    Facts { path: m.path.clone(), size, rows }
}

/// Which files of a folder are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Photos,
    Videos,
    Documents,
    Stars,
}

impl Filter {
    pub const ALL: [Filter; 5] = [Filter::All, Filter::Photos, Filter::Videos, Filter::Documents, Filter::Stars];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Photos => "Photos",
            Filter::Videos => "Videos",
            Filter::Documents => "Documents",
            Filter::Stars => "Favourites",
        }
    }

    pub fn takes(self, kind: Kind, star: bool) -> bool {
        match self {
            Filter::All => true,
            Filter::Photos => kind == Kind::Photo,
            Filter::Videos => kind == Kind::Video,
            Filter::Documents => kind.is_document(),
            Filter::Stars => star,
        }
    }

    /// For a photo among mostly photos the few documents would only be in the way.
    pub fn for_first(kind: Kind, all: &[Media]) -> Self {
        let photos = all.iter().filter(|m| m.kind == Kind::Photo).count();
        let documents = all.iter().filter(|m| m.kind.is_document()).count();
        let only = kind == Kind::Photo && documents > 0 && photos * 2 > all.len() && !all.iter().any(|m| m.kind == Kind::Video);
        if only { Filter::Photos } else { Filter::All }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_becomes_an_album_with_the_newest_first() {
        let dir = std::env::temp_dir().join(format!("winorbit-album-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub.jpg")).unwrap();
        for (name, age) in [("old.JPG", 900), ("new.pdf", 10), ("clip.mp4", 500), ("notes.txt", 700), ("tool.exe", 1), (".hidden.png", 1)] {
            let f = fs::File::create(dir.join(name)).unwrap();
            f.set_modified(std::time::SystemTime::now() - Duration::from_secs(age * 86400)).unwrap();
        }
        let a = read(dir.to_string_lossy().into());
        let names: Vec<_> = a.media.iter().map(|m| (m.name(), m.kind)).collect();
        assert_eq!(names, [("new.pdf", Kind::Pdf), ("clip.mp4", Kind::Video), ("notes.txt", Kind::Text), ("old.JPG", Kind::Photo)]);
        let _ = fs::remove_dir_all(dir);
        assert!(read("Z:\\no such folder".into()).media.is_empty());
    }

    #[test]
    fn documents_step_aside_only_among_photos() {
        let m = |p: &str| single(p).unwrap();
        let holiday = [m("a.jpg"), m("b.jpg"), m("c.jpg"), m("ticket.pdf")];
        assert_eq!(Filter::for_first(Kind::Photo, &holiday), Filter::Photos);
        assert_eq!(Filter::for_first(Kind::Pdf, &holiday), Filter::All);
        assert_eq!(Filter::for_first(Kind::Photo, &[m("a.jpg"), m("b.pdf"), m("c.pdf")]), Filter::All);
        assert_eq!(Filter::for_first(Kind::Photo, &holiday[..3]), Filter::All);
    }
}
