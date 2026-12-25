use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::sys::shell::unix;

/// How many children a folder card shows.
pub const MAX_CHILDREN: usize = 24;

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub path: Arc<str>,
    pub is_dir: bool,
    pub size: u64,
    pub modified: i64,
}

#[derive(Debug, Default)]
pub struct Listing {
    /// Most recently changed first.
    pub entries: Vec<Entry>,
    pub folders: usize,
    pub files: usize,
    pub bytes: u64,
    pub git_branch: Option<String>,
    pub error: Option<String>,
}

pub fn list(dir: &str) -> Listing {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            let error = match e.kind() {
                std::io::ErrorKind::NotFound => "Folder not found".into(),
                std::io::ErrorKind::PermissionDenied => "No permission to read this folder".into(),
                _ => e.to_string(),
            };
            return Listing { error: Some(error), ..Default::default() };
        }
    };
    let mut out = Listing { git_branch: git_branch(dir), ..Default::default() };
    for e in rd.flatten() {
        const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
        let Ok(m) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if m.file_attributes() & HIDDEN_OR_SYSTEM != 0 || name.starts_with('.') {
            continue;
        }
        if m.is_dir() {
            out.folders += 1;
        } else {
            out.files += 1;
            out.bytes += m.len();
        }
        out.entries.push(Entry {
            name,
            path: e.path().to_string_lossy().into(),
            is_dir: m.is_dir(),
            size: m.len(),
            modified: m.modified().map_or(0, unix),
        });
    }
    out.entries.sort_by_key(|e| -e.modified);
    out.entries.truncate(MAX_CHILDREN);
    out
}

#[derive(Debug, Clone)]
pub struct Recent {
    pub path: Arc<str>,
    pub at: i64,
    pub is_dir: bool,
    pub size: u64,
}

const NOISE: [&str; 12] = [
    "node_modules", "target", "dist", "build", "__pycache__", "venv", "vendor", "intermediate", "binaries",
    "deriveddatacache", "saved", "cache",
];

/// Files changed most recently below `roots`. Generated folders are skipped, one folder may
/// contribute only a few entries, and the walk gives up quietly on very large trees.
pub fn recently_changed(roots: &[Arc<str>], max: usize) -> Vec<Recent> {
    const DEPTH: usize = 4;
    const PER_FOLDER: usize = 3;
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut queue: VecDeque<(PathBuf, usize)> = roots.iter().map(|r| (PathBuf::from(&**r), 0)).collect();
    let mut seen = HashSet::new();
    let mut all: Vec<Recent> = vec![];
    while let Some((dir, depth)) = queue.pop_front() {
        if Instant::now() > deadline {
            break;
        }
        if !seen.insert(dir.to_string_lossy().to_lowercase()) {
            continue;
        }
        let mut here: Vec<Recent> = vec![];
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            let Ok(m) = e.metadata() else { continue };
            if name.starts_with('.') || name == "desktop.ini" || name.ends_with(".tmp") {
                continue;
            }
            if m.is_dir() {
                if depth + 1 < DEPTH && !NOISE.contains(&name.as_str()) {
                    queue.push_back((e.path(), depth + 1));
                }
            } else {
                let at = m.modified().map_or(0, unix);
                here.push(Recent { path: e.path().to_string_lossy().into(), at, is_dir: false, size: m.len() });
            }
        }
        here.sort_by_key(|r| -r.at);
        all.extend(here.into_iter().take(PER_FOLDER));
    }
    all.sort_by_key(|r| -r.at);
    all.truncate(max);
    all
}

fn git_branch(dir: &str) -> Option<String> {
    let head = fs::read_to_string(Path::new(dir).join(".git").join("HEAD")).ok()?;
    let head = head.trim();
    Some(head.strip_prefix("ref: refs/heads/").map_or_else(|| head.chars().take(8).collect(), str::to_string))
}

fn ext(path: &str) -> String {
    Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Pictures that can be decoded directly, e.g. as a wallpaper.
pub fn is_picture(path: &str) -> bool {
    matches!(ext(path).as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff")
}

/// Files the shell can render a real thumbnail for.
pub fn has_thumbnail(path: &str) -> bool {
    matches!(
        ext(path).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "heic" | "avif" | "ico" | "svg" | "mp4" | "mkv"
            | "mov" | "webm" | "avi" | "pdf"
    )
}

/// Known text formats only, so that things like `.env` or key files never appear on screen.
pub fn is_text(path: &str) -> bool {
    matches!(
        ext(path).as_str(),
        "txt" | "md" | "rs" | "toml" | "json" | "jsonl" | "yaml" | "yml" | "js" | "jsx" | "ts" | "tsx" | "py" | "c" | "h"
            | "cpp" | "hpp" | "cs" | "go" | "java" | "kt" | "swift" | "rb" | "php" | "lua" | "sh" | "ps1" | "bat" | "html"
            | "css" | "scss" | "xml" | "csv" | "log" | "sql" | "ini" | "glsl" | "wgsl" | "hlsl" | "gd" | "lock"
    )
}

pub fn preview(path: &str) -> Option<String> {
    let mut buf = vec![0u8; 8192];
    let mut f = fs::File::open(path).ok()?;
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]).ok()? {
            0 => break,
            k => n += k,
        }
    }
    buf.truncate(n);
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&buf);
    let lines: Vec<String> =
        text.lines().take(48).map(|l| l.replace('\t', "    ").chars().take(130).collect()).collect();
    Some(lines.join("\n")).filter(|s| !s.trim().is_empty())
}
