//! What of a picture can glow: its bright parts, in three sets by colour, so that each can move to other tones.
use orbit_core::Col;

use crate::sys::gfx::Pixels;

pub const PARTS: usize = 3;
const HUES: usize = 36;

/// Hue from 0 to 1, how colourful and how bright.
fn hsv(p: &[u8]) -> (f32, f32, f32) {
    let [b, g, r] = [p[0], p[1], p[2]].map(|v| v as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    if d < 1e-4 {
        return (0.0, 0.0, hi);
    }
    let h = if hi == r {
        (g - b) / d
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h / 6.0).rem_euclid(1.0), d / hi, hi)
}

/// Around the circle, at most half of it.
fn apart(a: f32, b: f32) -> f32 {
    let d = (a - b).abs();
    d.min(1.0 - d)
}

fn bright(v: f32) -> f32 {
    let t = ((v - 0.3) / 0.5).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The colours that make up the picture, the most common first.
fn hues(p: &Pixels) -> [f32; PARTS] {
    let mut much = [0.0f32; HUES];
    for px in p.data.as_chunks::<4>().0 {
        let (h, s, v) = hsv(px);
        much[(h * HUES as f32) as usize % HUES] += s * bright(v);
    }
    let mut out = [0.0; PARTS];
    for i in 0..PARTS {
        let top = (0..HUES).max_by(|&a, &b| much[a].total_cmp(&much[b])).unwrap_or(0);
        // a picture of one colour: all parts are that colour
        out[i] = if much[top] > 0.0 || i == 0 { (top as f32 + 0.5) / HUES as f32 } else { out[0] };
        for (n, m) in much.iter_mut().enumerate() {
            if apart((n as f32 + 0.5) / HUES as f32, out[i]) < 0.13 {
                *m = 0.0;
            }
        }
    }
    out
}

/// One of the parts, a little blurred. It has no opacity of its own, so that drawing it only ever adds light.
pub fn glow(p: &Pixels, part: u8) -> Pixels {
    let hues = hues(p);
    let mut light: Vec<[f32; 3]> = Vec::with_capacity(p.data.len() / 4);
    for px in p.data.as_chunks::<4>().0 {
        let (h, s, v) = hsv(px);
        let near = hues.map(|c| (-(apart(h, c) / 0.1).powi(2)).exp() + 1e-3);
        let share = near[part as usize % PARTS] / near.iter().sum::<f32>();
        let k = bright(v) * (share * s + (1.0 - s) / PARTS as f32);
        light.push([px[0] as f32 * k, px[1] as f32 * k, px[2] as f32 * k]);
    }
    let (w, h) = (p.w as usize, p.h as usize);
    let mut soft = light.clone();
    for _ in 0..2 {
        soft = blurred(&soft, w, h, (w / 90).max(1));
    }
    let data = light.iter().zip(&soft).flat_map(|(a, b)| {
        let v = |i: usize| (a[i] * 0.5 + b[i] * 0.7).min(255.0) as u8;
        [v(0), v(1), v(2), 0]
    });
    Pixels { w: p.w, h: p.h, data: data.collect() }
}

/// The mean of all pixels up to `r` away, across and then down.
fn blurred(p: &[[f32; 3]], w: usize, h: usize, r: usize) -> Vec<[f32; 3]> {
    let pass = |src: &[[f32; 3]], n: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
        let mut out = vec![[0.0f32; 3]; src.len()];
        for line in 0..lines {
            let get = |i: isize| src[at(line, i.clamp(0, n as isize - 1) as usize)];
            let r = r as isize;
            let mut sum = [0.0f32; 3];
            (-r..=r).for_each(|i| (0..3).for_each(|c| sum[c] += get(i)[c]));
            for i in 0..n {
                out[at(line, i)] = sum.map(|v| v / (2 * r + 1) as f32);
                let (new, old) = (get(i as isize + r + 1), get(i as isize - r));
                (0..3).for_each(|c| sum[c] += new[c] - old[c]);
            }
        }
        out
    };
    let across = pass(p, w, h, &|y, x| y * w + x);
    pass(&across, h, w, &|x, y| y * w + x)
}

/// The colour of a part at full brightness. None if there is next to nothing of it.
pub fn tint(p: &Pixels) -> Option<Col> {
    let mut sum = [0u64; 3];
    p.data.as_chunks::<4>().0.iter().for_each(|px| (0..3).for_each(|i| sum[i] += px[2 - i] as u64));
    let top = *sum.iter().max()?;
    if top < p.data.len() as u64 / 4 {
        return None; // less than one of 255 steps on average
    }
    // much less grey than the mean of many shades
    let low = *sum.iter().min()? as f32 / top as f32;
    let c = sum.map(|v| (v as f32 / top as f32 - low * 0.8) / (1.0 - low * 0.8));
    Some([c[0], c[1], c[2], 1.0])
}

/// The colours of a picture for the ring.
pub fn tints(p: &Pixels) -> [Option<Col>; PARTS] {
    std::array::from_fn(|i| tint(&glow(p, i as u8)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stripes, each as wide as its number says. Colours as blue, green, red.
    fn stripes(all: &[([u8; 3], usize)]) -> Pixels {
        let row: Vec<u8> = all.iter().flat_map(|(c, n)| [c[0], c[1], c[2], 255].repeat(*n)).collect();
        Pixels { w: row.len() as u32 / 4, h: 40, data: row.repeat(40) }
    }

    #[test]
    fn black_stays_black_and_nothing_gets_darker() {
        let p = stripes(&[([0, 0, 0], 100), ([255, 60, 20], 60)]);
        let g = glow(&p, 0);
        assert!(g.data[..4 * 80].iter().all(|v| *v == 0), "far from the light");
        assert!(g.data.as_chunks::<4>().0.iter().all(|px| px[3] == 0), "covers nothing");
        // one colour: the three share it, and together they are as bright
        assert!((0..PARTS as u8).map(|i| glow(&p, i).data[4 * 150] as u32).sum::<u32>() > 200);
    }

    #[test]
    fn the_parts_have_the_colours_of_the_picture() {
        let p = stripes(&[([255, 40, 0], 90), ([200, 0, 255], 60), ([0, 120, 255], 30)]);
        let [Some(blue), Some(pink), Some(orange)] = tints(&p) else { panic!("{:?}", tints(&p)) };
        assert!(blue[2] == 1.0 && blue[0] < 0.2, "{blue:?}");
        assert!(pink[0] == 1.0 && pink[2] > 0.6, "{pink:?}");
        assert!(orange[0] == 1.0 && orange[2] < 0.2, "{orange:?}");
    }

    #[test]
    fn a_picture_without_colour_glows_too() {
        let p = stripes(&[([0, 0, 0], 50), ([240, 240, 240], 50)]);
        assert!((0..PARTS as u8).all(|i| glow(&p, i).data[4 * 90] > 40));
        assert_eq!(tints(&stripes(&[([9, 9, 9], 50)])), [None; PARTS]);
    }
}
