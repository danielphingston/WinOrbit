//! Listens while the map wants to move to the music, on a thread of its own. Nothing is open while nobody looks or nothing plays.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use super::glow;
use super::loader::{Msg, Outbox};
use super::spectrum::{Analyser, Spectrum};
use crate::sys::ear::{self, Ear};
use crate::sys::player::{Players, Title};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Want {
    pub calm: bool,
    pub players_only: bool,
    /// The colours of the album cover are needed.
    pub cover: bool,
    /// How often a second to report.
    pub hz: u32,
}

/// How often to look for sound while there is none, and at the players.
const LOOK: Duration = Duration::from_millis(250);
/// After this long without a sound the device is closed. An open one can keep the computer awake.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Shared {
    want: Mutex<Option<Want>>,
    changed: Condvar,
    /// A player plays, as far as that was asked.
    playing: AtomicBool,
}

impl Shared {
    fn now(&self) -> Option<Want> {
        *self.want.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Until something of this kind is wanted.
    fn wait(&self, kind: fn(&Want) -> bool) -> Want {
        let mut want = self.want.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(w) = want.filter(kind) {
                return w;
            }
            want = self.changed.wait(want).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// For a while, or until something else is wanted.
    fn rest(&self, t: Duration) {
        let want = self.want.lock().unwrap_or_else(|e| e.into_inner());
        drop(self.changed.wait_timeout(want, t));
    }
}

pub struct Listener {
    shared: Arc<Shared>,
    want: Option<Want>,
}

impl Listener {
    pub fn new(out: Outbox) -> Listener {
        let shared = Arc::<Shared>::default();
        let start = |name: &str, run: fn(&Shared, &Outbox)| {
            let (s, out) = (shared.clone(), out.clone());
            let run = move || {
                // the players never answer a thread that has messages to see to, as one from init_com
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                run(&s, &out);
            };
            std::thread::Builder::new().name(name.into()).spawn(run).expect("spawn listener");
        };
        start("listener", |s, out| loop {
            s.wait(|_| true);
            listen(s, out);
        });
        start("players", watch);
        Listener { shared, want: None }
    }

    /// True if this is something new.
    pub fn set(&mut self, want: Option<Want>) -> bool {
        if self.want == want {
            return false;
        }
        self.want = want;
        *self.shared.want.lock().unwrap_or_else(|e| e.into_inner()) = want;
        self.shared.changed.notify_all();
        true
    }
}

/// Until nothing is wanted any more.
fn listen(s: &Shared, out: &Outbox) {
    let mut analyser = Analyser::default();
    let mut heard = Vec::new();
    let mut before = Spectrum::default();
    let mut ear: Option<Ear> = None;
    let (mut last, mut looked) = (Instant::now(), Instant::now() - LOOK);
    let mut loud = Instant::now();
    while let Some(want) = s.now() {
        if looked.elapsed() >= LOOK {
            looked = Instant::now();
            if ear.as_ref().is_some_and(|e| e.left() || loud.elapsed() > PATIENCE) {
                ear = None;
            }
            if ear.is_none() && ear::sounds() {
                ear = Ear::open().ok();
                loud = Instant::now();
            }
        }
        heard.clear();
        if ear.as_ref().is_some_and(|e| e.read(&mut heard).is_err()) {
            ear = None;
        }
        if want.players_only && !s.playing.load(Relaxed) {
            heard.fill(0.0);
        }
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        let now = analyser.hear(&heard, dt, want.calm);
        if !now.still() {
            loud = last;
        }
        if now != before {
            before = now;
            out.send(Msg::Heard(Box::new(now)));
        }
        if ear.is_none() && now.still() {
            s.rest(LOOK);
        } else {
            // finer than waiting for the condition, which goes by the system clock
            std::thread::sleep(Duration::from_secs_f64(1.0 / want.hz as f64).saturating_sub(last.elapsed()));
        }
    }
}

/// Watches the players, apart from the sound: some take their time to answer.
fn watch(s: &Shared, out: &Outbox) {
    let mut players = None;
    let mut known: Option<Title> = None;
    loop {
        let want = s.wait(|w| w.players_only || w.cover);
        if players.is_none() {
            players = Players::new().ok();
        }
        if let Some(p) = &players {
            s.playing.store(want.players_only && p.playing(), Relaxed);
            if want.cover {
                // some players name the title before they have its cover: then it is asked for again
                if let Ok((title, Some(cover))) = p.cover(known.as_ref()) {
                    known = Some(title);
                    out.send(Msg::Tints(None, glow::tints(&cover)));
                }
            }
        }
        s.rest(LOOK * 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::loader::Loader;
    use crate::data::spectrum::BANDS;
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY};

    /// Three quarters of a second of a tone that can hardly be heard.
    fn wav() -> Vec<u8> {
        const HZ: u32 = 48_000;
        let tone = (0..HZ * 3 / 4).map(|i| ((i as f32 * 1000.0 * std::f32::consts::TAU / HZ as f32).sin() * 130.0) as i16);
        let data: Vec<u8> = tone.flat_map(i16::to_le_bytes).collect();
        let n = data.len() as u32;
        let mut out = b"RIFF".to_vec();
        out.extend((36 + n).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend([16u32, 1 | 1 << 16, HZ, HZ * 2, 2 | 16 << 16].iter().flat_map(|v| v.to_le_bytes()));
        out.extend(b"data");
        out.extend(n.to_le_bytes());
        out.extend(data);
        out
    }

    #[test]
    #[ignore = "needs a sound device"]
    fn the_players_answer() {
        let ask = || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let p = Players::new().unwrap();
            println!("playing: {}, cover: {:?}", p.playing(), p.cover(None).map(|c| c.1.map(|i| (i.w, i.h))));
        };
        let t = std::thread::spawn(ask);
        (0..50).take_while(|_| !t.is_finished()).for_each(|_| std::thread::sleep(Duration::from_millis(100)));
        assert!(t.is_finished(), "no answer");
        t.join().unwrap();
    }

    #[test]
    #[ignore = "needs a sound device"]
    fn it_hears_what_the_computer_plays_and_then_rests() {
        let (loader, rx) = Loader::new(Default::default());
        let mut l = Listener::new(loader.out.clone());
        let want = Want { calm: false, players_only: false, cover: true, hz: 60 };
        assert!(l.set(Some(want)) && !l.set(Some(want)));
        let busy = ear::sounds();
        let sound = wav();
        unsafe { assert!(PlaySoundW(PCWSTR(sound.as_ptr() as _), None, SND_MEMORY | SND_ASYNC).as_bool()) };
        std::thread::sleep(Duration::from_millis(3000));
        let mut heard: Vec<Spectrum> = vec![];
        for m in rx.try_iter() {
            match m {
                Msg::Heard(s) => heard.push(*s),
                Msg::Tints(None, t) => println!("the colours of the cover: {t:.2?}"),
                _ => {}
            }
        }
        let best = heard.iter().max_by(|a, b| a.mid.total_cmp(&b.mid)).expect("nothing heard");
        let top = (0..BANDS).max_by(|&a, &b| best.bands[a].total_cmp(&best.bands[b])).unwrap();
        println!("{} reports, the loudest band is {top}: {:.2}", heard.len(), best.bands[top]);
        // what else plays is louder than the tone
        assert!(busy || ((20..26).contains(&top) && heard.last().unwrap().still()), "{:?}", heard.last());
        // and nothing at all once nobody looks
        l.set(None);
        std::thread::sleep(Duration::from_millis(300));
        rx.try_iter().for_each(drop);
        unsafe { assert!(PlaySoundW(PCWSTR(sound.as_ptr() as _), None, SND_MEMORY | SND_ASYNC).as_bool()) };
        std::thread::sleep(Duration::from_millis(700));
        assert!(!rx.try_iter().any(|m| matches!(m, Msg::Heard(_))));
    }
}
