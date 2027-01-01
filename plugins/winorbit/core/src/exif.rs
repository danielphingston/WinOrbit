//! What a camera writes into its JPEG files: which way up they are, when they were taken, and how.
use crate::gallery::seconds;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Exif {
    /// 1 to 8 as in the standard. 0 if it is not said.
    pub turn: u8,
    /// When it was taken, in seconds since 1970 of the camera's own time.
    pub taken: Option<i64>,
    pub camera: Option<String>,
    /// Aperture, time, sensitivity and focal length, as people write them.
    pub settings: Vec<String>,
}

struct Tiff<'a> {
    data: &'a [u8],
    little: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }

    /// The entry for a tag in the directory at this place: where its value is, and how many there are.
    fn find(&self, dir: usize, tag: u16) -> Option<(usize, usize)> {
        let n = self.u16(dir)? as usize;
        let at = (0..n).map(|i| dir + 2 + i * 12).find(|&e| self.u16(e) == Some(tag))?;
        let count = self.u32(at + 4)? as usize;
        let size = count.checked_mul(match self.u16(at + 2)? {
            1 | 2 | 7 => 1,
            3 => 2,
            4 | 9 => 4,
            5 | 10 => 8,
            _ => return None,
        })?;
        Some((if size <= 4 { at + 8 } else { self.u32(at + 8)? as usize }, count))
    }

    fn text(&self, dir: usize, tag: u16) -> Option<String> {
        let (at, n) = self.find(dir, tag)?;
        let raw = self.data.get(at..at.checked_add(n.min(200))?)?;
        let text = String::from_utf8_lossy(raw).trim_matches(['\0', ' ']).to_string();
        (!text.is_empty()).then_some(text)
    }

    fn ratio(&self, dir: usize, tag: u16) -> Option<(f64, f64)> {
        let (at, n) = self.find(dir, tag)?;
        if n != 1 {
            return None; // not a ratio but two numbers, as some programs write them
        }
        let (a, b) = (self.u32(at)? as f64, self.u32(at + 4)? as f64);
        (a > 0.0 && b > 0.0).then_some((a, b))
    }
}

/// "2026:06:12 14:03:09"
fn moment(s: &str) -> Option<i64> {
    let n: Vec<u32> = s.split([':', ' ']).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let &[y, m, d, h, min, sec] = &n[..] else { return None };
    let fine = (1900..2200).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) && h < 24 && min < 60 && sec < 61;
    fine.then(|| seconds(y as i64, m, d, (h, min, sec)))
}

/// Reads the beginning of a JPEG file. `None` if it is no such file or says nothing.
pub fn read(jpeg: &[u8]) -> Option<Exif> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    let data = loop {
        let head = jpeg.get(at..at + 4)?;
        // The picture itself begins, or this is no longer a list of segments.
        if head[0] != 0xFF || head[1] == 0xDA {
            return None;
        }
        let len = u16::from_be_bytes([head[2], head[3]]) as usize;
        let body = jpeg.get(at + 4..(at + 2 + len).min(jpeg.len()))?;
        if let (0xE1, Some(tiff)) = (head[1], body.strip_prefix(b"Exif\0\0")) {
            break tiff;
        }
        at += 2 + len;
    };
    let t = Tiff { data, little: data.starts_with(b"II") };
    let dir = t.u32(4)? as usize;
    let mut out = Exif::default();
    if let Some((at, _)) = t.find(dir, 0x0112) {
        out.turn = t.u16(at).filter(|v| (1..=8).contains(v)).unwrap_or(0) as u8;
    }
    let (make, model) = (t.text(dir, 0x010F), t.text(dir, 0x0110));
    out.camera = match (make, model) {
        (Some(a), Some(b)) if !b.to_lowercase().starts_with(&a.to_lowercase()) => Some(format!("{a} {b}")),
        (a, b) => b.or(a),
    };
    let sub = t.find(dir, 0x8769).and_then(|(at, _)| t.u32(at)).map(|v| v as usize);
    if let Some(sub) = sub {
        out.taken = t.text(sub, 0x9003).and_then(|s| moment(&s));
        if let Some((a, b)) = t.ratio(sub, 0x829D) {
            out.settings.push(format!("f/{:.1}", a / b));
        }
        if let Some((a, b)) = t.ratio(sub, 0x829A) {
            out.settings.push(if a < b { format!("1/{:.0} s", b / a) } else { format!("{:.1} s", a / b) });
        }
        if let Some(iso) = t.find(sub, 0x8827).and_then(|(at, _)| t.u16(at)) {
            out.settings.push(format!("ISO {iso}"));
        }
        if let Some((a, b)) = t.ratio(sub, 0x920A) {
            out.settings.push(format!("{:.0} mm", a / b));
        }
    }
    out.taken = out.taken.or_else(|| t.text(dir, 0x0132).and_then(|s| moment(&s)));
    Some(out)
}

/// Turns pixels of four bytes the way up that the camera says. Returns the new width and height as well.
pub fn upright(w: u32, h: u32, data: Vec<u8>, turn: u8) -> (u32, u32, Vec<u8>) {
    let (wu, hu) = (w as usize, h as usize);
    if !(2..=8).contains(&turn) || data.len() != wu * hu * 4 || data.is_empty() {
        return (w, h, data);
    }
    let (nw, nh) = if turn >= 5 { (hu, wu) } else { (wu, hu) };
    let mut out = vec![0u8; data.len()];
    for (y, row) in out.chunks_exact_mut(nw * 4).enumerate().take(nh) {
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (sx, sy) = match turn {
                2 => (wu - 1 - x, y),
                3 => (wu - 1 - x, hu - 1 - y),
                4 => (x, hu - 1 - y),
                5 => (y, x),
                6 => (y, hu - 1 - x),
                7 => (wu - 1 - y, hu - 1 - x),
                _ => (wu - 1 - y, x),
            };
            let at = (sy * wu + sx) * 4;
            px.copy_from_slice(&data[at..at + 4]);
        }
    }
    (nw as u32, nh as u32, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG that says it is on its side, was taken on 12 June 2026, and with what.
    fn jpeg(little: bool) -> Vec<u8> {
        let n16 = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let n32 = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut t: Vec<u8> = if little { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
        t.extend(n32(8));
        let entry = |tag: u16, kind: u16, count: u32, v: [u8; 4]| [&n16(tag)[..], &n16(kind), &n32(count), &v].concat();
        let short = |v: u16| [n16(v)[0], n16(v)[1], 0, 0];
        // Directory with three entries at 8, ends at 8 + 2 + 36 + 4 = 50; the second one at 50 with two: 50 + 2 + 24 + 4 = 80.
        t.extend(n16(3));
        t.extend(entry(0x0110, 2, 4, *b"X10\0"));
        t.extend(entry(0x0112, 3, 1, short(6)));
        t.extend(entry(0x8769, 4, 1, n32(50)));
        t.extend(n32(0));
        t.extend(n16(2));
        t.extend(entry(0x829A, 5, 1, n32(100)));
        t.extend(entry(0x9003, 2, 20, n32(80)));
        t.extend(n32(0));
        t.extend(b"2026:06:12 14:03:09\0");
        t.extend(n32(1));
        t.extend(n32(250));
        let body = [b"Exif\0\0".to_vec(), t].concat();
        let seg = |kind: u8, body: &[u8]| [&[0xFF, kind][..], &(body.len() as u16 + 2).to_be_bytes(), body].concat();
        [vec![0xFF, 0xD8], seg(0xE0, b"JFIF\0"), seg(0xE1, &body), vec![0xFF, 0xDA, 0, 0]].concat()
    }

    #[test]
    fn a_camera_is_understood_in_either_byte_order() {
        for little in [true, false] {
            let e = read(&jpeg(little)).unwrap();
            assert_eq!((e.turn, e.camera.as_deref()), (6, Some("X10")));
            assert_eq!(e.taken, Some(seconds(2026, 6, 12, (14, 3, 9))));
            assert_eq!(e.settings, ["1/250 s"]);
        }
    }

    #[test]
    fn broken_files_never_panic() {
        let good = jpeg(true);
        for n in 0..good.len() {
            let _ = read(&good[..n]);
            for v in [0u8, 0x7F, 0xFF] {
                let mut bad = good.clone();
                bad[n] = v;
                let _ = read(&bad);
            }
        }
        assert_eq!((read(b"GIF89a"), moment("0000:00:00 00:00:00")), (None, None));
    }

    #[test]
    fn pictures_are_turned_upright() {
        // 3 by 2, numbered row by row.
        let px: Vec<u8> = (1..=6).flat_map(|v| [v; 4]).collect();
        let turned = |t| {
            let (w, h, d) = upright(3, 2, px.clone(), t);
            (w, h, d.chunks(4).map(|c| c[0]).collect::<Vec<_>>())
        };
        assert_eq!(turned(1), (3, 2, vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(turned(3), (3, 2, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(turned(6), (2, 3, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(turned(8), (2, 3, vec![3, 6, 2, 5, 1, 4]));
        assert_eq!((turned(2).2, turned(4).2), (vec![3, 2, 1, 6, 5, 4], vec![4, 5, 6, 1, 2, 3]));
        assert_eq!((turned(5).2, turned(7).2), (vec![1, 4, 2, 5, 3, 6], vec![6, 3, 5, 2, 4, 1]));
    }
}
