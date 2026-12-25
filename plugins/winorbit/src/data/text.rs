//! Reads the part of a text file around one place, so a file of many gigabytes opens and
//! scrolls like a small one. Places are byte offsets: finding a line number would mean reading
//! everything before it.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

/// Rows are wrapped to this many columns, whatever the zoom, so text never re-flows.
const COLS: usize = 108;
/// Rows drawn as one piece of text.
pub const BLOCK: usize = 16;
const BACK: u64 = 96 << 10;
const AHEAD: u64 = 160 << 10;

/// A stretch of a file, cut into rows.
pub struct Chunk {
    /// Of the whole file.
    pub size: u64,
    /// Where each row begins in the file.
    pub rows: Vec<u64>,
    /// The rows' text, [`BLOCK`] rows at a time.
    pub blocks: Vec<String>,
    /// Whether it reaches the beginning and the end of the file.
    pub first: bool,
    pub last: bool,
}

/// `None` if the file cannot be read, is empty or is not text. `brief` reads only what a small
/// card shows.
pub fn read(path: &str, at: u64, brief: bool) -> Option<Chunk> {
    let mut f = File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let at = at.min(size);
    let from = at.saturating_sub(BACK);
    let to = size.min(at + if brief { AHEAD / 16 } else { AHEAD });
    let mut buf = Vec::with_capacity((to - from) as usize);
    f.seek(SeekFrom::Start(from)).ok()?;
    f.take(to - from).read_to_end(&mut buf).ok()?;
    if buf.contains(&0) {
        return None;
    }
    let last = from + buf.len() as u64 >= size;
    let (start, end, broken) = whole_lines(&buf, (at - from) as usize, from == 0, last);
    let mut rows = vec![];
    let mut blocks: Vec<String> = vec![];
    let mut cur = String::new();
    let mut in_block = 0usize;
    let mut any_text = false;
    let mut pos = start;
    for line in buf[start..end].split_inclusive(|&b| b == b'\n') {
        wrap(line, from + pos as u64, &mut rows, |seg| {
            if in_block == BLOCK {
                blocks.push(std::mem::take(&mut cur));
                in_block = 0;
            }
            if in_block > 0 {
                cur.push('\n');
            }
            append_clean(&mut cur, seg);
            any_text |= seg.chars().any(|c| !c.is_whitespace() && c != '\u{FEFF}');
            in_block += 1;
        });
        pos += line.len();
    }
    if in_block > 0 {
        blocks.push(cur);
    }
    if broken && rows.len() > 1 {
        rows.pop(); // the rest of this row was not read
        if let Some(last_b) = blocks.last_mut() {
            if let Some(nl) = last_b.rfind('\n') {
                last_b.truncate(nl);
            } else {
                blocks.pop();
            }
        }
    }
    if !any_text && from == 0 && last {
        return None;
    }
    Some(Chunk { size, rows, blocks, first: from == 0, last })
}

/// The part of `buf` to show: complete lines, unless one is longer than what was read. The bool
/// says that the last line is cut off.
fn whole_lines(buf: &[u8], at: usize, first: bool, last: bool) -> (usize, usize, bool) {
    let middle = |i: usize| buf.get(i).is_some_and(|b| b & 0xC0 == 0x80); // inside a character
    let mut start = 0;
    if !first {
        start = buf[..at].iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
        while middle(start) {
            start += 1;
        }
    }
    if last {
        return (start, buf.len(), false);
    }
    if let Some(i) = buf.iter().rposition(|&b| b == b'\n').filter(|&i| i > at) {
        return (start, i + 1, false);
    }
    let mut end = buf.len();
    while end > start && buf.get(end - 1).is_some_and(|b| b & 0x80 != 0) {
        end -= 1; // perhaps half a character
        if buf[end] & 0xC0 == 0xC0 {
            break;
        }
    }
    (start, end.max(start), true)
}

fn append_clean(out: &mut String, s: &str) {
    if !s.contains('\t') && !s.contains('\u{FEFF}') {
        out.push_str(s);
        return;
    }
    for c in s.chars() {
        match c {
            '\t' => out.push_str("    "),
            '\u{FEFF}' => {}
            _ => out.push(c),
        }
    }
}

/// Cuts one line into rows, between words where possible.
fn wrap(line: &[u8], at: u64, rows: &mut Vec<u64>, mut emit: impl FnMut(&str)) {
    let most = line.len();
    let line = String::from_utf8_lossy(line);
    let line = line.trim_end_matches(['\n', '\r']);
    let mut begin = 0; // byte in `line` where the row starts
    let mut cols = 0;
    let mut space = None; // (byte after the last space, columns up to there)
    let mut push = |from: usize, to: usize| {
        rows.push(at + from.min(most) as u64); // text that is not UTF-8 grows while it is decoded
        emit(&line[from..to]);
    };
    for (i, c) in line.char_indices() {
        let w = match c {
            '\t' => 4,
            '\u{1100}'.. => 2,
            _ => 1,
        };
        if cols + w > COLS {
            let (cut, used) = space.filter(|s: &(usize, usize)| s.1 > COLS * 2 / 3).unwrap_or((i, cols));
            push(begin, cut);
            (begin, cols, space) = (cut, cols - used, None);
        }
        cols += w;
        if c == ' ' || c == '\t' {
            space = Some((i + 1, cols));
        }
    }
    push(begin, line.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, content: &[u8]) -> String {
        let p = std::env::temp_dir().join(format!("winorbit-text-{}-{name}", std::process::id()));
        std::fs::write(&p, content).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn row(c: &Chunk, i: usize) -> &str {
        c.blocks[i / BLOCK].split('\n').nth(i % BLOCK).unwrap()
    }

    #[test]
    fn the_middle_of_a_big_file_reads_like_its_beginning() {
        let all: String = (0..60_000).map(|i| format!("line {i} über\n")).collect();
        let p = file("big", all.as_bytes());
        let c = read(&p, all.len() as u64 / 2, false).unwrap();
        assert!(!c.first && !c.last && c.size == all.len() as u64);
        assert!(*c.rows.last().unwrap() - c.rows[0] < BACK + AHEAD);
        for i in [0, 1, BLOCK, c.rows.len() - 1] {
            assert!(all[c.rows[i] as usize..].starts_with(&format!("{}\n", row(&c, i))), "{}", row(&c, i));
        }
        let end = read(&p, u64::MAX, false).unwrap();
        assert!(end.last && row(&end, end.rows.len() - 1) == "line 59999 über");
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn a_file_that_is_one_endless_line_still_scrolls() {
        let p = file("line", "äbc".repeat(300_000).as_bytes());
        let c = read(&p, 500_000, false).unwrap();
        assert!(c.rows.len() > 1000 && !c.blocks[0].contains('\u{FFFD}'));
        assert!(c.rows.windows(2).all(|r| r[0] < r[1]));
        assert!(!c.blocks.last().unwrap().contains('\u{FFFD}'));
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn long_lines_break_between_words() {
        let (mut rows, mut texts) = (vec![], vec![]);
        wrap("word ".repeat(40).as_bytes(), 1000, &mut rows, |s| texts.push(s.to_string()));
        assert_eq!(rows, [1000, 1105]);
        assert_eq!(texts.concat(), "word ".repeat(40));
    }

    #[test]
    fn binary_and_blank_files_have_no_text() {
        for (name, content) in [("bin", &b"a\0b"[..]), ("blank", b" \r\n\n"), ("empty", b"")] {
            let p = file(name, content);
            assert!(read(&p, 0, true).is_none(), "{name}");
            std::fs::remove_file(p).unwrap();
        }
    }
}
