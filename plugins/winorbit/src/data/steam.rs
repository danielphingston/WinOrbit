use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use orbit_core::vdf::{self, AppInfo, Leaf};
use serde_json::Value;

use crate::sys::shell::reg_string;

#[derive(Debug, Clone)]
pub struct Game {
    pub id: u32,
    pub name: String,
    /// 0 when it is not installed.
    pub bytes: u64,
    pub minutes: u32,
    pub last_played: i64,
    pub cover: Option<Arc<str>>,
    pub hero: Option<Arc<str>>,
    /// Added to Steam by hand; launched through a different kind of id.
    pub shortcut: bool,
}

impl Game {
    pub fn installed(&self) -> bool {
        self.bytes > 0 || self.shortcut
    }
}

/// Launch URL for a Steam app or, with the top bit set, for a non-Steam shortcut.
pub fn launch_url(id: u32) -> String {
    let id = if id >> 31 == 1 { (id as u64) << 32 | 0x0200_0000 } else { id as u64 };
    format!("steam://rungameid/{id}")
}

#[derive(Debug, Clone)]
pub struct Shelf {
    pub title: String,
    /// Positions in [`Library::games`].
    pub games: Vec<usize>,
}

/// The user's games, most recently played first, and how they are grouped in Steam.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub games: Vec<Game>,
    pub shelves: Vec<Shelf>,
}

struct Collection {
    title: String,
    favorite: bool,
    apps: Vec<u32>,
}

pub fn library() -> Library {
    let Some(root) = reg_string(r"Software\Valve\Steam", "SteamPath").map(PathBuf::from) else { return Library::default() };
    let user = active_user(&root);
    let played = user.as_deref().map(play_times).unwrap_or_default();
    let (collections, hidden) = user.as_deref().map(collections).unwrap_or_default();
    let mut found = installed(&root);
    for (id, name) in user.as_deref().map(shortcuts).unwrap_or_default() {
        found.insert(id, (name, 0));
    }
    let needed: HashSet<u32> = collections
        .iter()
        .flat_map(|c| &c.apps)
        .chain(played.keys())
        .copied()
        .filter(|id| !found.contains_key(id) && !hidden.contains(id))
        .collect();
    if !needed.is_empty() {
        let info: HashMap<u32, AppInfo> = fs::read_dir(root.join("appcache/appinfo"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| fs::read(f.path()).ok())
            .flat_map(|b| vdf::app_info_filtered(&b, |id| needed.contains(&id)))
            .map(|a| (a.id, a))
            .collect();
        // What is known but not installed: anything filed in a collection or played before.
        for id in needed {
            if let Some(a) = info.get(&id).filter(|a| a.kind == "game") {
                found.insert(id, (a.name.clone(), 0));
            }
        }
    }
    let cache = root.join("appcache/librarycache");
    let mut games: Vec<Game> = found
        .into_iter()
        .filter(|(id, _)| !hidden.contains(id))
        .map(|(id, (name, bytes))| {
            let (minutes, last_played) = played.get(&id).copied().unwrap_or_default();
            let grid = |suffix: &str| {
                let dir = user.as_ref()?.join("config/grid");
                let f = ["jpg", "png"].iter().map(|e| dir.join(format!("{id}{suffix}.{e}"))).find(|p| p.is_file())?;
                Some(native(&f))
            };
            let dir = cache.join(id.to_string());
            let nested: Vec<PathBuf> =
                fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            Game {
                id,
                name,
                bytes,
                minutes,
                last_played,
                // Artwork the user picked wins over Steam's own.
                cover: grid("p").or_else(|| artwork(&cache, &dir, &nested, id, &["library_600x900.jpg", "library_capsule.jpg"])),
                hero: grid("_hero")
                    .or_else(|| artwork(&cache, &dir, &nested, id, &["library_hero.jpg", "header.jpg", "library_header.jpg"])),
                shortcut: id >> 31 == 1,
            }
        })
        .collect();
    games.sort_by(|a, b| b.last_played.cmp(&a.last_played).then_with(|| a.name.cmp(&b.name)));
    let shelves = shelve(&games, collections);
    Library { games, shelves }
}

/// Installed games first, then favourites, the other collections, and whatever is in none.
fn shelve(games: &[Game], mut collections: Vec<Collection>) -> Vec<Shelf> {
    let pick = |on: &dyn Fn(&Game) -> bool| (0..games.len()).filter(|&i| on(&games[i])).collect::<Vec<_>>();
    let mut out = vec![Shelf { title: "Installed".into(), games: pick(&Game::installed) }];
    collections.sort_by_key(|c| (!c.favorite, c.title.to_lowercase()));
    for c in &collections {
        out.push(Shelf { title: c.title.clone(), games: pick(&|g| c.apps.contains(&g.id)) });
    }
    let filed = |g: &Game| g.installed() || collections.iter().any(|c| c.apps.contains(&g.id));
    let title = if out.len() > 1 { "Not in a collection" } else { "Played before" };
    out.push(Shelf { title: title.into(), games: pick(&|g| !filed(g)) });
    out.retain(|s| !s.games.is_empty());
    out
}

/// The account whose settings changed last, which is the one in use.
fn active_user(root: &Path) -> Option<PathBuf> {
    let users = fs::read_dir(root.join("userdata")).ok()?.flatten().map(|e| e.path());
    users
        .filter_map(|p| Some((fs::metadata(p.join("config/localconfig.vdf")).ok()?.modified().ok()?, p)))
        .max_by_key(|u| u.0)
        .map(|u| u.1)
}

/// Collections with a fixed list of games, plus the hidden ones. Collections made of filter
/// rules store no list, so they cannot be shown.
fn collections(user: &Path) -> (Vec<Collection>, HashSet<u32>) {
    let file = user.join("config/cloudstorage/cloud-storage-namespace-1.json");
    parse_collections(&fs::read_to_string(file).unwrap_or_default())
}

fn parse_collections(src: &str) -> (Vec<Collection>, HashSet<u32>) {
    let (mut out, mut hidden) = (vec![], HashSet::new());
    let all: Vec<(String, Value)> = serde_json::from_str(src).unwrap_or_default();
    for (key, entry) in all {
        let Some(id) = key.strip_prefix("user-collections.") else { continue };
        let Some(v) = entry["value"].as_str().and_then(|s| serde_json::from_str::<Value>(s).ok()) else { continue };
        let apps: Vec<u32> =
            v["added"].as_array().into_iter().flatten().filter_map(|a| a.as_u64()?.try_into().ok()).collect();
        if id == "hidden" {
            hidden.extend(apps);
        } else if !apps.is_empty() {
            out.push(Collection { title: v["name"].as_str().unwrap_or(id).trim().into(), favorite: id == "favorite", apps });
        }
    }
    (out, hidden)
}

/// Games from outside Steam that the user added to it.
fn shortcuts(user: &Path) -> Vec<(u32, String)> {
    let b = fs::read(user.join("config/shortcuts.vdf")).unwrap_or_default();
    let (mut out, mut id) = (vec![], 0u32);
    vdf::walk_binary(&b, None, |path, k, v| match (path.len(), k.to_lowercase().as_str(), v) {
        (2, "appid", Leaf::Int(n)) => id = n as u32,
        (2, "appname", Leaf::Text(t)) if id >> 31 == 1 => out.push((id, t.to_string())),
        _ => {}
    });
    out
}

/// app id -> (name, size on disk).
fn installed(root: &Path) -> HashMap<u32, (String, u64)> {
    let mut libs = vec![root.to_path_buf()];
    if let Ok(src) = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        vdf::walk(&src, |_, k, v| {
            if k == "path" {
                libs.push(v.replace(r"\\", r"\").into());
            }
        });
    }
    // The registry says "e:/steam" and the library list "E:\Steam"; keying by app id keeps
    // the same library from being counted twice.
    let mut found = HashMap::new();
    for lib in libs {
        for f in fs::read_dir(lib.join("steamapps")).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(src) = fs::read_to_string(f.path()) else { continue };
            let (mut id, mut title, mut bytes) = (0u32, String::new(), 0u64);
            vdf::walk(&src, |path, k, v| {
                if path.len() == 1 {
                    match k {
                        "appid" => id = v.parse().unwrap_or(0),
                        "name" => title = v.to_string(),
                        "SizeOnDisk" => bytes = v.parse().unwrap_or(0),
                        _ => {}
                    }
                }
            });
            const REDISTRIBUTABLES: u32 = 228980;
            if id != 0 && id != REDISTRIBUTABLES && !title.is_empty() {
                found.insert(id, (title, bytes.max(1)));
            }
        }
    }
    found
}

/// app id -> (minutes played, last played).
fn play_times(user: &Path) -> HashMap<u32, (u32, i64)> {
    let mut out: HashMap<u32, (u32, i64)> = HashMap::new();
    let src = fs::read_to_string(user.join("config/localconfig.vdf")).unwrap_or_default();
    vdf::walk(&src, |path, k, v| {
        let [.., parent, id] = path else { return };
        let Some(id) = parent.eq_ignore_ascii_case("apps").then(|| id.parse::<u32>().ok()).flatten() else { return };
        match k {
            "Playtime" => out.entry(id).or_default().0 = v.parse().unwrap_or(0),
            "LastPlayed" => out.entry(id).or_default().1 = v.parse().unwrap_or(0),
            _ => {}
        }
    });
    out
}

/// Finds artwork in Steam's cache. Newer clients nest files under per-asset hash folders.
fn artwork(cache: &Path, dir: &Path, nested: &[PathBuf], id: u32, names: &[&str]) -> Option<Arc<str>> {
    names.iter().find_map(|n| {
        std::iter::once(dir.join(n))
            .chain(nested.iter().map(|d| d.join(n)))
            .chain([cache.join(format!("{id}_{n}"))])
            .find(|p| p.is_file())
            .map(|p| native(&p))
    })
}

fn native(p: &Path) -> Arc<str> {
    p.to_string_lossy().replace('/', r"\").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: u32, bytes: u64) -> Game {
        let (cover, hero) = (None, None);
        Game { id, name: format!("g{id}"), bytes, minutes: 0, last_played: 0, cover, hero, shortcut: id >> 31 == 1 }
    }

    #[test]
    fn shelves_follow_the_collections() {
        let src = r#"[
            ["user-collections.hidden", {"value": "{\"id\":\"hidden\",\"name\":\"Hidden\",\"added\":[9]}"}],
            ["user-collections.from-tag-maybe", {"value": "{\"name\":\"maybe \",\"added\":[2,3]}"}],
            ["user-collections.favorite", {"value": "{\"name\":\"Favorites\",\"added\":[3]}"}],
            ["user-collections.uc-1", {"value": "{\"name\":\"Rules\",\"added\":[],\"filterSpec\":{}}"}],
            ["user-collections.uc-2", {"is_deleted": true}],
            ["other", {"value": "x"}]]"#;
        let (c, hidden) = parse_collections(src);
        assert!(hidden.contains(&9) && c.len() == 2);
        let shelves = shelve(&[game(1, 5), game(2, 0), game(3, 7), game(4, 0)], c);
        let got: Vec<(&str, &[usize])> = shelves.iter().map(|s| (s.title.as_str(), &s.games[..])).collect();
        assert_eq!(got, [("Installed", &[0, 2][..]), ("Favorites", &[2]), ("maybe", &[1, 2]), ("Not in a collection", &[3])]);
        assert!(parse_collections("broken").0.is_empty());
    }

    #[test]
    fn shortcuts_use_the_long_id() {
        assert_eq!(launch_url(570), "steam://rungameid/570");
        assert_eq!(launch_url(0x8000_0001), "steam://rungameid/9223372041183297536");
    }
}
