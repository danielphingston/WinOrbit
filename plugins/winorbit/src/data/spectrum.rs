//! From sound samples to what moves on the screen. Knows neither where the sound is from nor what is drawn.
use std::f32::consts::{PI, TAU};

pub const BANDS: usize = 40;
/// Samples per second. More would only add tones above 12 kHz.
pub const HZ: u32 = 24_000;
/// 43 ms: short enough to be on the beat.
const WINDOW: usize = 1024;
const LOWEST: f32 = 45.0;
const HIGHEST: f32 = 10_000.0;
/// What is quieter than this stays quiet. All else fills the height, however low the volume.
const FLOOR: f32 = 0.004;

/// Everything from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spectrum {
    /// From the lowest tones to the highest.
    pub bands: [f32; BANDS],
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    /// 1 on a beat, and gone a moment later.
    pub beat: f32,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self { bands: [0.0; BANDS], bass: 0.0, mid: 0.0, high: 0.0, beat: 0.0 }
    }
}

impl Spectrum {
    pub fn still(&self) -> bool {
        self.beat < 0.004 && self.bands.iter().all(|b| *b < 0.004)
    }
}

pub struct Analyser {
    heard: [f32; WINDOW],
    now: Spectrum,
    /// The loudest band of the last seconds.
    peak: f32,
    /// What the bass is like without a beat.
    usual: f32,
    since_beat: f32,
    /// How long no samples came.
    gap: f32,
}

impl Default for Analyser {
    fn default() -> Self {
        Self { heard: [0.0; WINDOW], now: Spectrum::default(), peak: FLOOR, usual: 0.0, since_beat: 1.0, gap: 0.0 }
    }
}

/// How far to go in `dt` towards a value that is reached in about `t`.
fn part(dt: f32, t: f32) -> f32 {
    1.0 - (-dt / t).exp()
}

impl Analyser {
    /// `new`: the samples since last time, `dt` seconds of them or fewer. The rest is silence.
    pub fn hear(&mut self, new: &[f32], dt: f32, calm: bool) -> Spectrum {
        let due = ((dt * HZ as f32) as usize).min(WINDOW);
        let new = &new[new.len().saturating_sub(WINDOW)..];
        self.gap = if new.is_empty() { self.gap + dt } else { 0.0 };
        // packets are not always on time: only a longer gap is silence
        let shift = if self.gap > 0.06 { due } else { new.len() };
        self.heard.copy_within(shift.min(WINDOW).., 0);
        self.heard[WINDOW - shift..].fill(0.0);
        self.heard[WINDOW - shift..][..new.len()].copy_from_slice(new);

        let raw = bands(&self.heard);
        let top = raw.iter().copied().fold(0.0, f32::max);
        self.peak = (self.peak * (-dt / 5.0).exp()).max(top).max(FLOOR);
        let (rise, fall) = if calm { (0.35, 0.8) } else { (0.012, 0.17) };
        for (b, r) in self.now.bands.iter_mut().zip(raw) {
            // from a tenth of the peak on it can be seen
            let to = ((r / self.peak).powf(0.7) * 1.1 - 0.1).clamp(0.0, 1.0);
            *b += (to - *b) * part(dt, if to > *b { rise } else { fall });
        }
        let mean = |r: std::ops::Range<usize>| self.now.bands[r.clone()].iter().sum::<f32>() / r.len() as f32;
        (self.now.bass, self.now.mid, self.now.high) = (mean(0..9), mean(9..26), mean(26..BANDS));

        self.since_beat += dt;
        let bass = self.now.bass;
        self.now.beat *= (-dt / 0.2).exp();
        if !calm && bass > self.usual * 1.3 + 0.08 && self.since_beat > 0.22 {
            self.now.beat = 1.0;
            self.since_beat = 0.0;
        }
        self.usual += (bass - self.usual) * part(dt, 0.5);
        if self.now.still() {
            self.now = Spectrum::default();
        }
        self.now
    }
}

/// The strength of the tones in each band, the high ones raised, as music has less of them.
fn bands(x: &[f32; WINDOW]) -> [f32; BANDS] {
    let mut re = [0.0; WINDOW];
    let mut im = [0.0; WINDOW];
    for (i, (r, v)) in re.iter_mut().zip(x).enumerate() {
        *r = v * (0.5 - 0.5 * (TAU * i as f32 / WINDOW as f32).cos());
    }
    fft(&mut re, &mut im);
    let size = |k: usize| re[k].hypot(im[k]) * 4.0 / WINDOW as f32;
    let step = HZ as f32 / WINDOW as f32;
    let edge = |i: usize| LOWEST * (HIGHEST / LOWEST).powf(i as f32 / BANDS as f32) / step;
    std::array::from_fn(|i| {
        let (lo, hi) = (edge(i), edge(i + 1));
        // the lowest bands are narrower than the steps of the transform: in between is in between
        let at = |k: f32| size(k as usize) * (1.0 - k.fract()) + size(k as usize + 1) * k.fract();
        let inside = (lo.ceil() as usize..=hi as usize).map(size).fold(0.0, f32::max);
        inside.max(at((lo + hi) / 2.0)) * ((lo + hi) / 2.0 * step / 200.0).powf(0.45)
    })
}

/// In place; the length is a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (ws, wc) = (-2.0 * PI / len as f32).sin_cos();
        for start in (0..n).step_by(len) {
            let (mut c, mut s) = (1.0f32, 0.0f32);
            for a in start..start + len / 2 {
                let b = a + len / 2;
                let (xr, xi) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - xr, im[a] - xi);
                (re[a], im[a]) = (re[a] + xr, im[a] + xi);
                (c, s) = (c * wc - s * ws, c * ws + s * wc);
            }
        }
        len *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn tone(hz: f32, loud: f32, from: usize) -> Vec<f32> {
        (from..from + 400).map(|i| (TAU * hz * i as f32 / HZ as f32).sin() * loud).collect()
    }

    fn play(a: &mut Analyser, hz: f32, loud: f32, calm: bool) -> Spectrum {
        (0..30).map(|n| a.hear(&tone(hz, loud, n * 400), DT, calm)).last().unwrap()
    }

    #[test]
    fn a_tone_moves_the_bands_where_it_belongs() {
        for (hz, at) in [(60.0, 0..5), (1000.0, 20..26), (6000.0, 34..38)] {
            let s = play(&mut Analyser::default(), hz, 0.5, false);
            let top = (0..BANDS).max_by(|&a, &b| s.bands[a].total_cmp(&s.bands[b])).unwrap();
            assert!(at.contains(&top) && s.bands[top] > 0.9, "{hz} Hz is in band {top}: {}", s.bands[top]);
        }
    }

    #[test]
    fn quiet_music_moves_as_much_as_loud() {
        let at = |loud| play(&mut Analyser::default(), 1000.0, loud, false).mid;
        assert!((at(0.8) - at(0.05)).abs() < 0.02);
        assert!(play(&mut Analyser::default(), 1000.0, 0.0002, false).mid < 0.05, "noise is no music");
    }

    #[test]
    fn silence_ends_it() {
        let mut a = Analyser::default();
        assert!(!play(&mut a, 80.0, 0.5, false).still());
        // without packets, as Windows sends none while nothing plays
        let end = (0..120).map(|_| a.hear(&[], DT, false)).last().unwrap();
        assert_eq!(end, Spectrum::default());
    }

    #[test]
    fn calm_never_flashes() {
        let beats = |calm| {
            let mut a = Analyser::default();
            let one = |n: usize| if n % 30 < 6 { tone(60.0, 0.6, n * 400) } else { vec![0.0; 400] };
            let all: Vec<Spectrum> = (0..240).map(|n| a.hear(&one(n), DT, calm)).collect();
            let step = all.windows(2).map(|w| (w[1].bass - w[0].bass).abs()).fold(0.0, f32::max);
            (all.iter().filter(|s| s.beat == 1.0).count(), step)
        };
        let (lively, calm) = (beats(false), beats(true));
        assert!((6..=9).contains(&lively.0), "8 beats, seen {}", lively.0);
        assert!(calm.0 == 0 && calm.1 < 0.05, "{calm:?}");
    }
}
