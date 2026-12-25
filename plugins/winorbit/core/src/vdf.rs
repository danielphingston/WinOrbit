//! Minimal readers for Valve's KeyValues formats: text (libraryfolders.vdf, *.acf,
//! localconfig.vdf) and binary (shortcuts.vdf, appinfo).

/// Calls `f(path, key, value)` for every leaf, `path` being the enclosing block names.
pub fn walk<'a>(src: &'a str, mut f: impl FnMut(&[&'a str], &'a str, &'a str)) {
    let mut path: Vec<&str> = vec![];
    let mut key: Option<&str> = None;
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let start = i + 1;
                i = start;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                let tok = src.get(start..i.min(b.len())).unwrap_or("");
                match key.take() {
                    Some(k) => f(&path, k, tok),
                    None => key = Some(tok),
                }
            }
            b'{' => path.push(key.take().unwrap_or("")),
            b'}' => {
                path.pop();
                key = None;
            }
            _ => {}
        }
        i += 1;
    }
}

/// A leaf in the binary form of KeyValues.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Leaf<'a> {
    Text(&'a str),
    Int(i32),
    Other,
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn text(&mut self) -> Option<&'a str> {
        let n = self.0.iter().position(|&b| b == 0)?;
        let s = std::str::from_utf8(self.take(n)?).unwrap_or("");
        self.take(1)?;
        Some(s)
    }
}

/// Like [`walk`] for binary KeyValues. Keys are inline, or indexes into `keys` when given.
/// Returns None if the data ends early; everything before that has been reported.
pub fn walk_binary<'a>(b: &'a [u8], keys: Option<&[&'a str]>, mut f: impl FnMut(&[&'a str], &'a str, Leaf<'a>)) -> Option<()> {
    let mut c = Cursor(b);
    let mut path: Vec<&str> = vec![];
    while let Some(&[kind]) = c.take(1) {
        if kind == 8 {
            if path.pop().is_none() {
                break;
            }
            continue;
        }
        let key = match keys {
            Some(k) => k.get(c.u32()? as usize)?,
            None => c.text()?,
        };
        let leaf = match kind {
            0 => {
                path.push(key);
                continue;
            }
            1 => Leaf::Text(c.text()?),
            2 => Leaf::Int(c.u32()? as i32),
            3 | 4 | 6 => c.take(4).map(|_| Leaf::Other)?,
            7 | 10 => c.take(8).map(|_| Leaf::Other)?,
            _ => return None,
        };
        f(&path, key, leaf);
    }
    Some(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppInfo {
    pub id: u32,
    pub name: String,
    /// "game", "tool", "dlc", ... in lower case.
    pub kind: String,
}

/// Apps in one of Steam's `appcache/appinfo/appinfo_XX.vdf` files: a fixed-size index, a table
/// of key names, then one binary KeyValues block per app.
pub fn app_info(b: &[u8]) -> Vec<AppInfo> {
    app_info_filtered(b, |_| true)
}

/// Like [`app_info`], but skips decoding blocks whose app id does not satisfy `want`.
pub fn app_info_filtered(b: &[u8], want: impl Fn(u32) -> bool) -> Vec<AppInfo> {
    const MAGIC: [u8; 4] = [0x2A, 0x44, 0x56, 0x07];
    const INDEX: usize = 0x2C;
    const ENTRY: usize = 80;
    const HASH: usize = 20;
    let num = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize);
    let read = || {
        let (count, names, text) = (num(0x10)?, num(0x18)?, num(0x1C)?);
        let strings = INDEX.checked_add(count.checked_mul(ENTRY)?)?;
        let blocks = strings.checked_add(text)?;
        let mut c = Cursor(b.get(strings..blocks)?);
        let keys: Vec<&str> = (0..names).map_while(|_| c.text()).collect();
        let one = |i: usize| {
            let at = INDEX + i * ENTRY;
            let id = num(at)? as u32;
            if !want(id) {
                return None;
            }
            let (start, len) = (blocks.checked_add(num(at + 4)?)?, num(at + 8)?);
            let block = b.get(start.checked_add(HASH)?..start.checked_add(len)?)?;
            let (mut name, mut kind) = (String::new(), String::new());
            walk_binary(block, Some(&keys), |path, k, v| {
                if let (["appinfo", "common"], Leaf::Text(t)) = (path, v) {
                    match k {
                        "name" => name = t.into(),
                        "type" => kind = t.to_lowercase(),
                        _ => {}
                    }
                }
            });
            (!name.is_empty()).then_some(AppInfo { id, name, kind })
        };
        Some((0..count).filter_map(one).collect())
    };
    if b.starts_with(&MAGIC) { read().unwrap_or_default() } else { vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_nested_blocks_and_escapes() {
        let src = r#""root" { "0" { "path" "E:\\Steam" "apps" { "570" "1" } } "x" "a\"b" }"#;
        let mut got = vec![];
        walk(src, |p, k, v| got.push((p.join("/"), k.to_string(), v.to_string())));
        assert_eq!(got[0], ("root/0".into(), "path".into(), r"E:\\Steam".into()));
        assert_eq!(got[1], ("root/0/apps".into(), "570".into(), "1".into()));
        assert_eq!(got[2], ("root".into(), "x".into(), r#"a\"b"#.into()));
    }

    #[test]
    fn survives_truncated_input() {
        walk(r#""a" { "b" "unterminated\"#, |_, _, _| {});
    }

    /// One app, laid out like the real files.
    fn sample() -> Vec<u8> {
        let keys = b"appinfo\0common\0name\0type\0";
        let mut kv = vec![7u8; 20];
        for (kind, key) in [(0u8, 0u32), (0, 1)] {
            kv.push(kind);
            kv.extend(key.to_le_bytes());
        }
        for (key, text) in [(2u32, "Dota 2"), (3, "Game")] {
            kv.push(1);
            kv.extend(key.to_le_bytes());
            kv.extend(text.as_bytes());
            kv.push(0);
        }
        kv.extend([8, 8, 8]);
        let mut b = vec![0x2A, 0x44, 0x56, 0x07];
        for n in [1u32, 0, 256, 1, 80, 4, keys.len() as u32, kv.len() as u32, 0, 0, 570, 0, kv.len() as u32] {
            b.extend(n.to_le_bytes());
        }
        b.resize(0x2C + 80, 0);
        b.extend(keys);
        b.extend(kv);
        b
    }

    #[test]
    fn reads_app_names_from_the_binary_cache() {
        assert_eq!(app_info(&sample()), [AppInfo { id: 570, name: "Dota 2".into(), kind: "game".into() }]);
    }

    #[test]
    fn damaged_binary_files_are_survived() {
        let good = sample();
        for n in 0..good.len() {
            app_info(&good[..n]);
            let mut bad = good.clone();
            bad[n] = 0xFF;
            app_info(&bad);
        }
    }

    #[test]
    fn reads_shortcuts() {
        let b = b"\0shortcuts\0\x000\0\x02appid\0\x01\0\0\x80\x01appname\0sekiro\0\0tags\0\x08\x08\x08\x08";
        let mut got = vec![];
        walk_binary(b, None, |p, k, v| got.push((p.len(), k.to_string(), v)));
        assert_eq!(got, [(2, "appid".into(), Leaf::Int(i32::MIN + 1)), (2, "appname".into(), Leaf::Text("sekiro"))]);
    }
}
