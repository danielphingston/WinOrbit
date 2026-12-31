use std::collections::{HashSet, VecDeque};
use std::fs;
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
        if e.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if m.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
            continue;
        }
        if m.is_dir() {
            out.folders += 1;
        } else {
            out.files += 1;
            out.bytes += m.len();
        }
        let modified = m.modified().map_or(0, unix);
        if out.entries.len() == MAX_CHILDREN && modified <= out.entries[MAX_CHILDREN - 1].modified {
            continue;
        }
        let pos = out.entries.partition_point(|x| x.modified >= modified);
        if pos < MAX_CHILDREN {
            if out.entries.len() == MAX_CHILDREN {
                out.entries.pop();
            }
            out.entries.insert(
                pos,
                Entry {
                    name: e.file_name().to_string_lossy().into_owned(),
                    path: e.path().to_string_lossy().into(),
                    is_dir: m.is_dir(),
                    size: m.len(),
                    modified,
                },
            );
        }
    }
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
        let mut here: Vec<Recent> = Vec::with_capacity(PER_FOLDER);
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let fname = e.file_name();
            if fname.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if depth + 1 < DEPTH {
                    let name = fname.to_string_lossy();
                    if !NOISE.iter().any(|n| name.eq_ignore_ascii_case(n)) {
                        queue.push_back((e.path(), depth + 1));
                    }
                }
            } else {
                let name = fname.to_string_lossy();
                if name.eq_ignore_ascii_case("desktop.ini") || has_ext(&name, &["tmp"]) {
                    continue;
                }
                let at = m.modified().map_or(0, unix);
                if here.len() == PER_FOLDER && at <= here[PER_FOLDER - 1].at {
                    continue;
                }
                let pos = here.partition_point(|r| r.at >= at);
                if pos < PER_FOLDER {
                    if here.len() == PER_FOLDER {
                        here.pop();
                    }
                    here.insert(pos, Recent { path: e.path().to_string_lossy().into(), at, is_dir: false, size: m.len() });
                }
            }
        }
        all.extend(here);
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

fn has_ext(path: &str, exts: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Pictures that can be decoded directly, e.g. as a wallpaper.
pub fn is_picture(path: &str) -> bool {
    has_ext(path, &["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff"])
}

/// Photos that can be browsed in the in-home photo viewer.
pub fn is_viewable_photo(path: &str) -> bool {
    has_ext(path, &["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "gif", "heic", "avif"])
}

/// All non-hidden viewable photos in `dir`, most recently modified first.
pub fn list_photos(dir: &str) -> Vec<Arc<str>> {
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    let mut found: Vec<(i64, Arc<str>)> = vec![];
    for e in rd.flatten() {
        let name = e.file_name();
        if name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() || m.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
            continue;
        }
        let path = e.path().to_string_lossy().into_owned();
        if !is_viewable_photo(&path) {
            continue;
        }
        let modified = m.modified().map_or(0, unix);
        found.push((modified, path.into()));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    found.into_iter().map(|p| p.1).collect()
}

/// Files the shell can render a real thumbnail for.
pub fn has_thumbnail(path: &str) -> bool {
    has_ext(
        path,
        &[
            "png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff", "heic", "avif", "ico", "svg", "mp4", "mkv", "mov",
            "webm", "avi", "pdf",
        ],
    )
}

/// Known text formats only, so that things like `.env` or key files never appear on screen.
pub fn is_text(path: &str) -> bool {
    has_ext(
        path,
        &[
            "txt", "md", "rs", "toml", "json", "jsonl", "yaml", "yml", "js", "jsx", "ts", "tsx", "py", "c", "h", "cpp",
            "hpp", "cs", "go", "java", "kt", "swift", "rb", "php", "lua", "sh", "ps1", "bat", "html", "css", "scss", "xml",
            "csv", "log", "sql", "ini", "glsl", "wgsl", "hlsl", "gd", "lock",
        ],
    )
}
