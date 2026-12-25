//! Lazily loaded images, folder listings and text previews.
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crate::data::files::Listing;
use crate::data::loader::{ImgSrc, Job, Loader, Msg};
use crate::sys::gfx::{Gfx, Image, Pixels};

const SIZES: [u16; 5] = [48, 96, 256, 1024, 2560];
const FADE: f64 = 0.18;
const BUDGET: usize = 192 << 20;

enum Slot {
    Loading,
    Missing,
    Ready { img: Image, born: f64, used: f64 },
}

struct Dir {
    listing: Option<Arc<Listing>>,
    born: f64,
    asked: f64,
}

pub struct Assets {
    pub loader: Loader,
    images: HashMap<(ImgSrc, u16), Slot>,
    dirs: HashMap<Arc<str>, Dir>,
    previews: HashMap<Arc<str>, Option<Arc<str>>>,
    uploads: VecDeque<(ImgSrc, u16, Pixels)>,
    bytes: usize,
    pub now: f64,
    /// Something is still fading in.
    pub busy: bool,
}

impl Assets {
    pub fn new(loader: Loader) -> Self {
        Self {
            loader,
            images: HashMap::new(),
            dirs: HashMap::new(),
            previews: HashMap::new(),
            uploads: VecDeque::new(),
            bytes: 0,
            now: 0.0,
            busy: false,
        }
    }

    /// Takes results that belong here and hands back the rest.
    pub fn accept(&mut self, m: Msg) -> Option<Msg> {
        match m {
            Msg::Image(src, px, Some(p)) => self.uploads.push_back((src, px, p)),
            Msg::Image(src, px, None) => {
                self.images.insert((src, px), Slot::Missing);
            }
            Msg::List(path, l) => {
                let d = self.dirs.entry(path).or_insert(Dir { listing: None, born: self.now, asked: self.now });
                if d.listing.is_none() {
                    d.born = self.now;
                }
                d.listing = Some(Arc::new(l));
            }
            Msg::Preview(path, t) => {
                self.previews.insert(path, t.map(Into::into));
            }
            other => return Some(other),
        }
        None
    }

    /// Uploads a few decoded images per frame so a burst never causes a long frame.
    pub fn upload(&mut self, g: &Gfx) {
        self.busy = false;
        for _ in 0..6 {
            let Some((src, px, p)) = self.uploads.pop_front() else { break };
            self.bytes += p.data.len();
            let slot = g.image(&p).map_or(Slot::Missing, |img| Slot::Ready { img, born: self.now, used: self.now });
            self.images.insert((src, px), slot);
        }
        self.busy |= !self.uploads.is_empty();
        if self.bytes > BUDGET {
            let now = self.now;
            let bytes = &mut self.bytes;
            self.images.retain(|_, s| match s {
                Slot::Ready { img, used, .. } if now - *used > 4.0 => {
                    *bytes = bytes.saturating_sub((img.w * img.h * 4.0) as usize);
                    false
                }
                _ => true,
            });
        }
        if self.dirs.len() > 600 {
            let now = self.now;
            self.dirs.retain(|_, d| now - d.asked < 30.0);
        }
        if self.previews.len() > 300 {
            self.previews.clear();
        }
    }

    /// Drops everything tied to a lost GPU device; it reloads on demand.
    pub fn reset_gpu(&mut self) {
        self.images.clear();
        self.uploads.clear();
        self.bytes = 0;
    }

    /// Best image for drawing at `px` pixels with its fade-in alpha. A smaller version stands
    /// in while the right size loads, so nothing ever flickers back to empty.
    pub fn image(&mut self, src: &ImgSrc, px: f64) -> Option<(&Image, f32)> {
        let want = SIZES.iter().copied().find(|&s| s as f64 * 1.15 >= px).unwrap_or(SIZES[4]);
        let want = match src {
            ImgSrc::Icon(_) | ImgSrc::Handler(_) => want.min(256),
            ImgSrc::Thumb(_) => want.clamp(256, 1024),
            // Covers appear by the hundred, so the small ones stay small.
            _ => want.max(96),
        };
        let key = (src.clone(), want);
        if !self.images.contains_key(&key) {
            self.images.insert(key.clone(), Slot::Loading);
            self.loader.request(Job::Image(src.clone(), want));
        }
        let ready = |s: Option<&Slot>| matches!(s, Some(Slot::Ready { .. }));
        let mut best = None;
        if ready(self.images.get(&key)) {
            best = Some(key);
        } else {
            for s in SIZES.iter().rev() {
                let k = (src.clone(), *s);
                if ready(self.images.get(&k)) {
                    best = Some(k);
                    break;
                }
            }
        }
        // Only the first version of an image fades in; sharper ones replace it silently.
        let earliest = SIZES
            .iter()
            .filter_map(|s| match self.images.get(&(src.clone(), *s)) {
                Some(Slot::Ready { born, .. }) => Some(*born),
                _ => None,
            })
            .fold(f64::MAX, f64::min);
        let now = self.now;
        let Some(Slot::Ready { img, used, .. }) = self.images.get_mut(&best?) else { return None };
        *used = now;
        let alpha = ((now - earliest) / FADE).clamp(0.0, 1.0);
        self.busy |= alpha < 1.0;
        Some((img, alpha as f32))
    }

    /// True once a source is known to have no image at all.
    pub fn missing(&self, src: &ImgSrc) -> bool {
        let slot = |s: &u16| self.images.get(&(src.clone(), *s));
        SIZES.iter().any(|s| matches!(slot(s), Some(Slot::Missing)))
            && !SIZES.iter().any(|s| matches!(slot(s), Some(Slot::Loading | Slot::Ready { .. })))
    }

    /// Listing and its fade-in alpha. Refreshes every few seconds while something asks.
    pub fn dir(&mut self, path: &Arc<str>) -> Option<(Arc<Listing>, f64)> {
        let now = self.now;
        let d = self.dirs.entry(path.clone()).or_insert(Dir { listing: None, born: now, asked: f64::MIN });
        if now - d.asked > 4.0 {
            d.asked = now;
            self.loader.request(Job::List(path.clone()));
        }
        let alpha = ((now - d.born) / FADE).clamp(0.0, 1.0);
        let l = d.listing.clone()?;
        self.busy |= alpha < 1.0;
        Some((l, alpha))
    }

    pub fn preview(&mut self, path: &Arc<str>) -> Option<Arc<str>> {
        if let Some(p) = self.previews.get(path) {
            return p.clone();
        }
        self.previews.insert(path.clone(), None);
        self.loader.request(Job::Preview(path.clone()));
        None
    }
}
