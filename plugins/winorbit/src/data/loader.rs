//! Worker threads for disk and shell work. Newest request first, so whatever is on screen
//! now loads before things the camera has already flown past.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};

use orbit_core::Col;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::ai::Plan;
use super::album::{Album, Facts};
use super::files::{self, Listing, Recent};
use super::glow;
use super::spectrum::Spectrum;
use super::steam::{self, Library};
use super::telemetry::Telemetry;
use super::text::{self, Chunk};
use crate::host::Paper;
use crate::sys::audio::{Output, Sound};
use crate::sys::gfx::Pixels;
use crate::sys::pdf;
use crate::sys::shell;

pub const WM_DATA: u32 = WM_APP + 10;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImgSrc {
    /// Icon of a shell item.
    Icon(Arc<str>),
    /// Icon of whatever opens a command: `steam://…`, `https://…`, `wt.exe`.
    Handler(Arc<str>),
    /// Thumbnail of a file's contents.
    Thumb(Arc<str>),
    /// A symbol from the Windows icon font; drawn as text, never loaded.
    Glyph(char),
    /// An image file decoded directly.
    File(Arc<str>),
    /// A page of a PDF file, from 0.
    Page(Arc<str>, u32),
    /// What of an image file can glow, see [`glow::glow`].
    Glow(Arc<str>, u8),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Job {
    Image(ImgSrc, u16),
    List(Arc<str>),
    /// A text file around a byte offset; true = only as much as a small card shows.
    Text(Arc<str>, u64, bool),
    Apps,
    Games,
    /// The colours of an image file.
    Tints(Arc<str>),
    /// Recently used files, looking for changes below these folders.
    Recents(Vec<Arc<str>>),
}

pub struct App {
    pub name: String,
    pub id: Arc<str>,
    pub runs: u32,
    pub last: i64,
}

pub enum Msg {
    Image(ImgSrc, u16, Option<Pixels>),
    List(Arc<str>, Listing),
    Text(Arc<str>, Option<Chunk>),
    Apps(Vec<App>),
    Games(Library),
    Recents(Vec<Recent>),
    Telemetry(Arc<Telemetry>),
    Plan(Result<Plan, String>),
    Done(Result<String, String>),
    /// A wallpaper was chosen, or the dialog cancelled.
    Picture(Option<String>),
    /// A folder or file was picked to pin into an optional group (`is_dir` = folder).
    PickedPin(Option<String>, Option<String>, bool),
    /// What a folder holds for the viewer.
    Album(Album),
    Facts(Facts),
    /// The sizes of the pages of a PDF file. None if it cannot be read.
    Pages(Arc<str>, Vec<(f32, f32)>),
    /// What the computer plays.
    Heard(Box<Spectrum>),
    /// The colours of an image file, or of the album cover.
    Tints(Option<Arc<str>>, [Option<Col>; glow::PARTS]),
    /// The wallpaper, as it is now.
    Paper(Paper),
    /// In which frame it was looked at, and whether each minimised window has a picture.
    Pictures(u32, Vec<(isize, bool)>),
    /// The volume after a change, or why there was none.
    Sound(Result<Sound, String>),
    SoundMenu(Sound, Vec<Output>),
    /// Support for administrator windows was switched on or off, or failed to.
    /// Something the options show has changed.
    Setting(Result<String, String>),
}

/// Sends results to the UI thread and wakes it.
#[derive(Clone)]
pub struct Outbox {
    tx: Sender<Msg>,
    hwnd: isize,
    /// A wake-up is on its way that covers everything sent so far.
    notified: Arc<AtomicBool>,
}

impl Outbox {
    pub fn send(&self, m: Msg) {
        if self.tx.send(m).is_ok() && !self.notified.swap(true, Ordering::AcqRel) {
            let woken = unsafe { PostMessageW(HWND(self.hwnd as _), WM_DATA, WPARAM(0), LPARAM(0)) };
            if woken.is_err() {
                self.notified.store(false, Ordering::Release); // the next result tries again
            }
        }
    }

    /// Call before taking results. A swap, because it has to see what was sent before the wake-up.
    pub fn ack(&self) {
        self.notified.swap(false, Ordering::AcqRel);
    }
}

type Queue = Arc<(Mutex<Vec<Job>>, Condvar)>;
type TaskFn = Box<dyn FnOnce() -> Msg + Send + 'static>;
type TaskQueue = Arc<(Mutex<std::collections::VecDeque<TaskFn>>, Condvar)>;

pub struct Loader {
    queue: Queue,
    tasks: TaskQueue,
    pub out: Outbox,
}

impl Loader {
    pub fn new(hwnd: HWND) -> (Loader, Receiver<Msg>) {
        let (tx, rx) = channel();
        let out = Outbox { tx, hwnd: hwnd.0 as isize, notified: Arc::new(AtomicBool::new(false)) };
        let queue: Queue = Default::default();
        let tasks: TaskQueue = Default::default();
        for i in 0..3 {
            let (q, out) = (queue.clone(), out.clone());
            std::thread::Builder::new()
                .name(format!("loader-{i}"))
                .spawn(move || {
                    shell::init_com();
                    loop {
                        let job = {
                            let mut jobs = q.0.lock().unwrap_or_else(|e| e.into_inner());
                            loop {
                                match jobs.pop() {
                                    Some(j) => break j,
                                    None => jobs = q.1.wait(jobs).unwrap_or_else(|e| e.into_inner()),
                                }
                            }
                        };
                        out.send(run(job));
                    }
                })
                .expect("spawn loader");
        }
        for i in 0..2 {
            let (q, out) = (tasks.clone(), out.clone());
            std::thread::Builder::new()
                .name(format!("task-{i}"))
                .spawn(move || {
                    shell::init_com();
                    loop {
                        let f = {
                            let mut list = q.0.lock().unwrap_or_else(|e| e.into_inner());
                            loop {
                                match list.pop_front() {
                                    Some(f) => break f,
                                    None => list = q.1.wait(list).unwrap_or_else(|e| e.into_inner()),
                                }
                            }
                        };
                        out.send(f());
                    }
                })
                .expect("spawn task worker");
        }
        (Loader { queue, tasks, out }, rx)
    }

    pub fn request(&self, job: Job) {
        let mut jobs = self.queue.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = jobs.iter().position(|j| j == &job) {
            let last = jobs.len() - 1;
            jobs.swap(pos, last);
        } else {
            jobs.push(job);
            self.queue.1.notify_one();
        }
    }

    /// Runs `f` on the bounded task pool and reports its outcome as a message.
    pub fn task(&self, f: impl FnOnce() -> Msg + Send + 'static) {
        self.tasks.0.lock().unwrap_or_else(|e| e.into_inner()).push_back(Box::new(f));
        self.tasks.1.notify_one();
    }
}

fn run(job: Job) -> Msg {
    match job {
        Job::Image(src, px) => {
            let img = match &src {
                ImgSrc::Icon(n) => shell::shell_image(n, px as i32, true),
                ImgSrc::Handler(c) => shell::handler_exe(c).and_then(|n| shell::shell_image(&n, px as i32, true)),
                ImgSrc::Thumb(n) => shell::shell_image(n, px as i32, false),
                ImgSrc::Glyph(_) => None,
                ImgSrc::File(n) => shell::load_image(n, px as u32),
                ImgSrc::Page(n, page) => pdf::page(n, *page, px as u32),
                ImgSrc::Glow(n, part) => shell::load_image(n, px as u32).map(|p| glow::glow(&p, *part)),
            };
            Msg::Image(src, px, img)
        }
        Job::List(p) => {
            let l = files::list(&p);
            Msg::List(p, l)
        }
        Job::Text(p, at, brief) => {
            let c = text::read(&p, at, brief);
            Msg::Text(p, c)
        }
        Job::Tints(p) => {
            let tints = shell::load_image(&p, 256).map(|i| glow::tints(&i)).unwrap_or_default();
            Msg::Tints(Some(p), tints)
        }
        Job::Apps => Msg::Apps(apps()),
        Job::Games => Msg::Games(steam::library()),
        Job::Recents(roots) => Msg::Recents(recents(&roots)),
    }
}

/// Windows' own recent items plus files changed in the pinned folders. The former is empty
/// when the user has turned that tracking off.
fn recents(roots: &[Arc<str>]) -> Vec<Recent> {
    const MAX: usize = 12;
    let mut v = files::recently_changed(roots, MAX);
    for (path, at) in shell::recent_files(MAX) {
        if !v.iter().any(|r| r.path.eq_ignore_ascii_case(&path)) {
            let Ok(m) = std::fs::metadata(&path) else { continue };
            v.push(Recent { path: path.into(), at, is_dir: m.is_dir(), size: m.len() });
        }
    }
    v.sort_by_key(|r| -r.at);
    v.truncate(MAX);
    v
}

/// Installed apps, most used first. Uninstallers, manuals and web links are left out.
fn apps() -> Vec<App> {
    let usage = shell::app_usage();
    let now = shell::unix(std::time::SystemTime::now());
    let mut v: Vec<App> = shell::installed_apps()
        .into_iter()
        .filter(|(name, id)| {
            let n = name.to_lowercase();
            let junk = ["uninstall", "readme", "release notes", "documentation", "user guide", "website", "license"];
            let link = ["http://", "https://", "steam://"].iter().any(|p| id.starts_with(p));
            let doc = [".url", ".txt", ".html", ".htm", ".pdf", ".chm"].iter().any(|e| id.to_lowercase().ends_with(e));
            !link && !doc && !junk.iter().any(|j| n.contains(j))
        })
        .map(|(name, id)| {
            let (runs, last) = usage.iter().find(|u| u.0.eq_ignore_ascii_case(&id)).map_or((0, 0), |u| (u.1, u.2));
            App { name, id: id.into(), runs, last }
        })
        .collect();
    // Launch count that halves for every three weeks of disuse.
    let score = |a: &App| a.runs as f64 * 0.5f64.powf((now - a.last).max(0) as f64 / (21.0 * 86400.0));
    v.sort_by(|a, b| score(b).total_cmp(&score(a)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v.dedup_by(|a, b| a.name == b.name && a.id == b.id);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_wake_up_does_not_silence_later_ones() {
        let (tx, rx) = channel();
        let out = Outbox { tx, hwnd: 1, notified: Default::default() }; // no such window
        out.send(Msg::Done(Ok(String::new())));
        assert!(rx.try_recv().is_ok() && !out.notified.load(Ordering::Acquire));
    }
}
