//! Known folders and recently opened files.

use std::path::{Path, PathBuf};

use windows::core::Interface;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

use super::take;
use crate::sys::{from_wide, wide};

// ---- recents --------------------------------------------------------------------------

/// Recently opened files and folders, newest first, as (path, opened at unix seconds).
pub fn recent_files(max: usize) -> Vec<(String, i64)> {
    let Some(dir) = known_folder(&FOLDERID_Recent) else { return vec![] };
    let mut links: Vec<(PathBuf, i64)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "lnk"))
        .filter_map(|e| Some((e.path(), unix(e.metadata().ok()?.modified().ok()?))))
        .collect();
    links.sort_by_key(|l| -l.1);
    let mut out: Vec<(String, i64)> = vec![];
    for (link, at) in links.into_iter().take(max * 4) {
        let Some(path) = resolve_link(&link) else { continue };
        if !out.iter().any(|o| o.0.eq_ignore_ascii_case(&path)) && Path::new(&path).exists() {
            out.push((path, at));
            if out.len() == max {
                break;
            }
        }
    }
    out
}

fn resolve_link(link: &Path) -> Option<String> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let f: IPersistFile = l.cast().ok()?;
        f.Load(wide(&link.to_string_lossy()).p(), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        l.GetPath(&mut buf, &mut WIN32_FIND_DATAW::default(), 0).ok()?;
        Some(from_wide(&buf)).filter(|s| !s.is_empty())
    }
}

pub fn unix(t: std::time::SystemTime) -> i64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(|p| take(p).into()) }
}

pub fn app_data() -> PathBuf {
    known_folder(&FOLDERID_RoamingAppData).unwrap_or_else(|| ".".into()).join("WinOrbit")
}

pub fn pictures() -> PathBuf {
    known_folder(&FOLDERID_Pictures).unwrap_or_else(|| PathBuf::from(home()))
}

pub fn home() -> String {
    known_folder(&FOLDERID_Profile).map_or_else(|| r"C:\".into(), |p| p.to_string_lossy().into_owned())
}

pub fn program_files() -> PathBuf {
    known_folder(&FOLDERID_ProgramFiles).unwrap_or_else(|| r"C:\Program Files".into())
}
