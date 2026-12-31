//! Lazily loaded images, folder listings and texts.
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crate::data::files::Listing;
use crate::data::loader::{ImgSrc, Job, Loader, Msg};
use crate::sys::gfx::{Gfx, Image, Pixels};
use crate::ui::assets_budget::{drop_now, over, Copy};
use crate::ui::reader::{Page, Reader};

const SIZES: [u16; 7] = [48, 96, 256, 512, 1024, 2560, 5120];
const FADE: f64 = 0.18;
/// Seconds between looks at what can go.
const SWEEP: f64 = 3.0;
/// Seconds until a picture that could not be had is asked for again.
const RETRY: f64 = 120.0;
/// Cap on decoded bitmaps waiting in RAM to be uploaded to the GPU.
const MAX_UPLOAD_BYTES: usize = 64 << 20;

enum Slot {
    Loading,
    /// There was none at this time.
    Missing(f64),
    Ready { img: Image, born: f64, used: f64 },
}

struct Slots {
    by_size: [Option<Slot>; SIZES.len()],
    earliest: f64,
}

impl Default for Slots {
    fn default() -> Self {
        Self { by_size: std::array::from_fn(|_| None), earliest: f64::MAX }
    }
}

impl Slots {
    fn recompute_earliest(&mut self) {
        self.earliest = self
            .by_size
            .iter()
            .filter_map(|s| match s {
                Some(Slot::Ready { born, .. }) => Some(*born),
                _ => None,
            })
            .fold(f64::MAX, f64::min);
    }

    fn is_empty(&self) -> bool {
        self.by_size.iter().all(Option::is_none)
    }
}

struct Dir {
    listing: Option<Arc<Listing>>,
    born: f64,
    asked: f64,
}

pub struct Assets {
    pub loader: Loader,
    images: HashMap<ImgSrc, Slots>,
    dirs: HashMap<Arc<str>, Dir>,
    pub reader: Reader,
    uploads: VecDeque<(ImgSrc, u16, Pixels)>,
    upload_bytes: usize,
    bytes: usize,
    swept: f64,
    pub now: f64,
    /// Something is still fading in.
    pub busy: bool,
}

fn size(img: &Image) -> usize {
    (img.w * img.h * 4.0) as usize
}

fn tier(px: u16) -> Option<usize> {
    SIZES.iter().position(|&s| s == px)
}

impl Assets {
    pub fn new(loader: Loader) -> Self {
        Self {
            loader,
            images: HashMap::new(),
            dirs: HashMap::new(),
            reader: Reader::default(),
            uploads: VecDeque::new(),
            upload_bytes: 0,
            bytes: 0,
            swept: 0.0,
            now: 0.0,
            busy: false,
        }
    }

    /// Takes results that belong here and hands back the rest.
    pub fn accept(&mut self, m: Msg) -> Option<Msg> {
        match m {
            Msg::Image(src, px, Some(p)) => {
                while self.upload_bytes + p.data.len() > MAX_UPLOAD_BYTES {
                    let Some((old_src, old_px, old_p)) = self.uploads.pop_front() else { break };
                    self.upload_bytes = self.upload_bytes.saturating_sub(old_p.data.len());
                    if let (Some(i), Some(s)) = (tier(old_px), self.images.get_mut(&old_src)) {
                        if matches!(s.by_size[i], Some(Slot::Loading)) {
                            s.by_size[i] = None;
                        }
                    }
                }
                self.upload_bytes += p.data.len();
                self.uploads.push_back((src, px, p));
            }
            Msg::Image(src, px, None) => {
                if let Some(i) = tier(px) {
                    let slot = &mut self.images.entry(src).or_default().by_size[i];
                    if !matches!(slot, Some(Slot::Ready { .. })) {
                        *slot = Some(Slot::Missing(self.now));
                    }
                }
            }
            Msg::List(path, l) => {
                let d = self.dirs.entry(path).or_insert(Dir { listing: None, born: self.now, asked: self.now });
                if d.listing.is_none() {
                    d.born = self.now;
                }
                d.listing = Some(Arc::new(l));
            }
            Msg::Text(path, chunk) => self.reader.accept(path, chunk),
            other => return Some(other),
        }
        None
    }

    /// Uploads a few decoded images per frame so a burst never causes a long frame.
    pub fn upload(&mut self, g: &Gfx) {
        self.busy = false;
        for _ in 0..6 {
            let Some((src, px, p)) = self.uploads.pop_front() else { break };
            self.upload_bytes = self.upload_bytes.saturating_sub(p.data.len());
            let Some(i) = tier(px) else { continue };
            let entry = self.images.entry(src).or_default();
            if let Some(Slot::Ready { img, .. }) = entry.by_size[i].take() {
                self.bytes = self.bytes.saturating_sub(size(&img));
            }
            match g.image(&p) {
                Ok(img) => {
                    self.bytes += size(&img);
                    entry.earliest = entry.earliest.min(self.now);
                    entry.by_size[i] = Some(Slot::Ready { img, born: self.now, used: self.now });
                }
                Err(_) => {
                    entry.by_size[i] = Some(Slot::Missing(self.now));
                }
            }
        }
        self.busy |= !self.uploads.is_empty();
        let since = self.now - self.swept;
        if since > SWEEP || (over(self.bytes) && since > 0.5) {
            self.swept = self.now;
            self.sweep();
        }
        if self.dirs.len() > 200 {
            let now = self.now;
            self.dirs.retain(|_, d| now - d.asked < 30.0);
        }
    }

    fn sweep(&mut self) {
        let mut keys: Vec<(ImgSrc, usize)> = vec![];
        let mut copies: Vec<Copy<&ImgSrc>> = vec![];
        for (src, slots) in &self.images {
            for (i, s) in slots.by_size.iter().enumerate() {
                if let Some(Slot::Ready { img, used, .. }) = s {
                    keys.push((src.clone(), i));
                    copies.push(Copy { src, bytes: size(img), used: *used });
                }
            }
        }
        let gone: Vec<(ImgSrc, usize)> = drop_now(&copies, self.now).into_iter().map(|i| keys[i].clone()).collect();
        for (src, i) in gone {
            if let Some(slots) = self.images.get_mut(&src) {
                if let Some(Slot::Ready { img, .. }) = slots.by_size[i].take() {
                    self.bytes = self.bytes.saturating_sub(size(&img));
                }
                slots.recompute_earliest();
            }
        }
        self.images.retain(|_, slots| !slots.is_empty());
    }

    /// Drops everything on the GPU, because its device is lost or the memory is better used
    /// elsewhere. It reloads on demand.
    pub fn reset_gpu(&mut self) {
        self.images.clear();
        self.uploads.clear();
        self.upload_bytes = 0;
        self.bytes = 0;
    }

    /// Releases GPU and cached RAM data while hidden or while a game has the screen.
    pub fn rest(&mut self) {
        self.reset_gpu();
        self.dirs.clear();
        self.reader.drop_chunks();
    }

    /// Best image for drawing at `px` pixels with its fade-in alpha. A smaller version stands
    /// in while the right size loads, so nothing ever flickers back to empty.
    pub fn image(&mut self, src: &ImgSrc, px: f64) -> Option<(&Image, f32)> {
        let want = SIZES.iter().copied().find(|&s| s as f64 * 1.15 >= px).unwrap_or(SIZES[SIZES.len() - 1]);
        let want = match src {
            ImgSrc::Icon(_) | ImgSrc::Handler(_) => want.min(256),
            ImgSrc::Thumb(_) => want.clamp(256, 1024),
            // Covers appear by the hundred, so the small ones stay small.
            _ => want.max(96),
        };
        let want_i = tier(want)?;
        if !self.images.contains_key(src) {
            self.images.insert(src.clone(), Slots::default());
        }
        let slots = self.images.get_mut(src)?;
        let wanted = &mut slots.by_size[want_i];
        let ask = match wanted {
            None => {
                *wanted = Some(Slot::Loading);
                true
            }
            // Still counts as missing meanwhile, so that what stands in for it does not blink.
            Some(Slot::Missing(at)) if self.now - *at > RETRY => {
                *at = self.now;
                true
            }
            _ => false,
        };
        if ask {
            self.loader.request(Job::Image(src.clone(), want));
        }
        let best_i = if matches!(slots.by_size[want_i], Some(Slot::Ready { .. })) {
            want_i
        } else {
            (0..SIZES.len()).rev().find(|&i| matches!(slots.by_size[i], Some(Slot::Ready { .. })))?
        };
        let earliest = slots.earliest;
        let now = self.now;
        let Some(Slot::Ready { img, used, .. }) = &mut slots.by_size[best_i] else { return None };
        *used = now;
        let alpha = ((now - earliest) / FADE).clamp(0.0, 1.0);
        self.busy |= alpha < 1.0;
        Some((img, alpha as f32))
    }

    /// The file has another picture now. The old one is shown until the new one is there.
    pub fn reload(&self, path: &str) {
        let of = |src: &ImgSrc| matches!(src, ImgSrc::File(p) | ImgSrc::Glow(p, _) if &**p == path);
        for (src, slots) in self.images.iter().filter(|i| of(i.0)) {
            let there = SIZES.iter().zip(&slots.by_size).filter(|s| s.1.is_some());
            there.for_each(|(&px, _)| self.loader.request(Job::Image(src.clone(), px)));
        }
    }

    /// True once a source is known to have no image at all.
    pub fn missing(&self, src: &ImgSrc) -> bool {
        let Some(slots) = self.images.get(src) else { return false };
        slots.by_size.iter().any(|s| matches!(s, Some(Slot::Missing(_))))
            && !slots.by_size.iter().any(|s| matches!(s, Some(Slot::Loading | Slot::Ready { .. })))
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

    pub fn text(&mut self, path: &Arc<str>) -> &mut Page {
        self.reader.page(path, &self.loader, self.now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_picture_stays_missing_while_it_is_asked_for_again() {
        let (loader, _rx) = Loader::new(Default::default());
        let mut a = Assets::new(loader);
        let src = ImgSrc::File("no such picture".into());
        assert!(a.image(&src, 90.0).is_none() && !a.missing(&src));
        a.accept(Msg::Image(src.clone(), 96, None));
        for now in [1.0, 121.0, 122.0, 500.0] {
            a.now = now;
            a.sweep();
            assert!(a.image(&src, 90.0).is_none() && a.missing(&src), "at {now} s");
        }
        let Some(Slot::Missing(asked)) = a.images[&src].by_size[1] else { panic!() };
        assert_eq!(asked, 500.0);
    }
}
