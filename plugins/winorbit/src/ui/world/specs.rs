//! What each card says: a spec for every kind of thing, and the app behind a window.
use std::sync::Arc;

use orbit_core::{Dock, Target};

use super::{Body, Sources, Spec, Thing, APPS_FOLDER};
use crate::data::files::Recent;
use crate::data::loader::{App, ImgSrc};
use crate::data::steam::{launch_url, Game};
use crate::sys::windows::Win;
use crate::ui::places::Place;
use crate::ui::{ago, plural};

pub(super) fn window_spec(w: &Win) -> Spec {
    Spec {
        thing: Thing::Window(w.hwnd),
        title: w.title.clone(),
        sub: w.app.to_string(),
        icon: Some(ImgSrc::Icon(w.exe.clone())),
        body: Body::Window(w.clone()),
        shelf: None,
    }
}

/// The open windows by workspace: those with a number, those with a name, and last the windows that are on none.
/// On a workspace the topmost comes last, as it is drawn over the others; else the most recently used first.
/// `None` while nothing is tiled.
pub(super) fn by_workspace(wins: &[Win]) -> Option<Vec<Spec>> {
    wins.iter().find(|w| w.space.is_some())?;
    let (mut all, rest): (Vec<&Win>, Vec<&Win>) = wins.iter().partition(|w| w.space.is_some());
    all.reverse();
    let fills = |w: &Win| w.space.as_ref().is_some_and(|s| w.rect.w >= s.screen.w && w.rect.h >= s.screen.h);
    all.extend(rest);
    all.sort_by_cached_key(|w| {
        let name = w.space.as_ref().map(|s| s.name.clone());
        let number = name.as_ref().and_then(|n| n.strip_prefix("Workspace ")?.split_whitespace().next()?.parse::<u32>().ok());
        (name.is_none(), number.is_none(), number, name, fills(w))
    });
    let shelf = |w: &Win| format!("space:{}", w.space.as_ref().map_or("Not tiled", |s| &s.name)).into();
    Some(all.into_iter().map(|w| Spec { shelf: Some(shelf(w)), ..window_spec(w) }).collect())
}

/// Most recently used window that belongs to an installed app.
pub(super) fn running(app: &App, wins: &[Win]) -> Option<isize> {
    let id = app.id.to_lowercase();
    let exe = id.ends_with(".exe").then(|| id.rsplit('\\').next().unwrap_or(&id).to_string());
    // Packaged apps: "Name_hash!Entry" runs from "...\WindowsApps\Name_version__hash\".
    let package = id.split_once('!').and_then(|(f, _)| f.rsplit_once('_')).map(|(n, _)| format!(r"\windowsapps\{n}_"));
    wins.iter()
        .find(|w| {
            let path = w.exe.to_lowercase();
            match (&exe, &package) {
                (Some(e), _) => path.ends_with(&format!(r"\{e}")),
                (_, Some(p)) => path.contains(p.as_str()),
                _ => w.app.eq_ignore_ascii_case(&app.name),
            }
        })
        .map(|w| w.hwnd)
}

pub(super) fn app_spec(x: &App, wins: &[Win], now: i64) -> Spec {
    let running = running(x, wins);
    let sub = match (running, x.runs) {
        (Some(_), _) => "running".into(),
        (None, 0) => "not used yet".into(),
        (None, n) => format!("{} · {}", ago(now, x.last), plural(n as usize, "launch").replace("launchs", "launches")),
    };
    Spec {
        thing: Thing::App(x.id.clone()),
        title: x.name.clone(),
        sub,
        icon: Some(app_icon(&x.id)),
        body: Body::App { runs: x.runs, running },
        shelf: None,
    }
}

pub(super) fn game_spec(g: &Game, shelf: Arc<str>, now: i64) -> Spec {
    let mut sub = match g.last_played {
        0 => "never played".into(),
        t if g.minutes < 60 => ago(now, t),
        t => format!("{} · {} h", ago(now, t), g.minutes / 60),
    };
    if !g.installed() {
        sub = format!("not installed · {sub}");
    }
    let icon = g.cover.clone().map(ImgSrc::File);
    Spec { thing: Thing::Game(g.id), title: g.name.clone(), sub, icon, body: Body::Game(g.clone()), shelf: Some(shelf) }
}

pub(super) fn recent_spec(r: &Recent, now: i64) -> Spec {
    let p = r.path.clone();
    let name = p.rsplit('\\').next().unwrap_or(&p).to_string();
    Spec {
        thing: if r.is_dir { Thing::Folder(p.clone()) } else { Thing::File(p.clone()) },
        title: name,
        sub: ago(now, r.at),
        icon: Some(ImgSrc::Icon(p)),
        body: if r.is_dir { Body::Folder } else { Body::File { size: r.size } },
        shelf: None,
    }
}

/// What a pin points at, for matching a hovered card back to its pin.
pub fn pin_thing(target: &Target) -> Thing {
    match target {
        Target::Folder { path } => Thing::Folder(path.as_str().into()),
        t => Thing::Link(t.clone()),
    }
}

pub(super) fn place_spec(p: &Place) -> Spec {
    Spec {
        thing: pin_thing(&p.target),
        title: p.title.into(),
        sub: p.words.into(),
        icon: Some(p.icon.clone()),
        body: if matches!(p.target, Target::Folder { .. }) { Body::Folder } else { Body::Link },
        shelf: None,
    }
}

/// The window an always-visible app shows: its most recently used one.
pub fn dock_window<'a>(command: &str, apps: &[App], wins: &'a [Win]) -> Option<&'a Win> {
    match command.strip_prefix(APPS_FOLDER) {
        Some(id) => {
            let hwnd = running(apps.iter().find(|a| &*a.id == id)?, wins)?;
            wins.iter().find(|w| w.hwnd == hwnd)
        }
        None => wins.iter().find(|w| w.exe.eq_ignore_ascii_case(command)),
    }
}

/// How to start the app a window belongs to. Installed apps are preferred over the bare exe,
/// because packaged ones cannot be started by path.
pub fn command_for(w: &Win, apps: &[App]) -> String {
    let app = apps.iter().find(|a| running(a, std::slice::from_ref(w)).is_some());
    app.map_or_else(|| w.exe.to_string(), |a| format!("{APPS_FOLDER}{}", a.id))
}

pub(super) fn dock_spec(d: &Dock, src: &Sources) -> Spec {
    let win = dock_window(&d.command, &src.apps, &src.windows);
    Spec {
        thing: Thing::Dock(d.command.as_str().into()),
        title: win.map_or(&d.title, |w| &w.title).clone(),
        sub: "not running · click to start".into(),
        icon: Some(ImgSrc::Icon(d.command.as_str().into())),
        body: win.map_or(Body::Link, |w| Body::Window(w.clone())),
        shelf: None,
    }
}

pub(super) fn pin_spec(title: &str, target: &Target, src: &Sources) -> Spec {
    let (sub, icon, body) = match target {
        Target::Folder { path } => (path.clone(), Some(ImgSrc::Icon(path.as_str().into())), Body::Folder),
        Target::Open { command, .. } => {
            let game = src.library.games.iter().find(|g| command.starts_with("steam:") && launch_url(g.id) == *command);
            let command: Arc<str> = command.as_str().into();
            let icon = match game {
                Some(g) => g.cover.clone().map(ImgSrc::File),
                None if command.starts_with("ms-settings:") => Some(ImgSrc::Glyph('\u{E713}')),
                None if command.contains(":\\") || command.starts_with("shell:") => Some(ImgSrc::Icon(command.clone())),
                None => Some(ImgSrc::Handler(command.clone())),
            };
            let sub = match (game, command.strip_prefix(APPS_FOLDER)) {
                (Some(_), _) => "Steam game".to_string(),
                (_, Some(_)) => "app".into(),
                _ => command.to_string(),
            };
            (sub, icon, Body::Link)
        }
        Target::PowerToys => {
            let app = src.apps.iter().find(|a| a.name.starts_with("PowerToys"));
            ("Win+Alt+Space".into(), app.map(|a| app_icon(&a.id)), Body::Link)
        }
    };
    Spec { thing: pin_thing(target), title: title.into(), sub, icon, body, shelf: None }
}

fn app_icon(id: &str) -> ImgSrc {
    ImgSrc::Icon(format!("{APPS_FOLDER}{id}").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::windows::Space;

    fn win(hwnd: isize, space: Option<&str>) -> Win {
        let space = space.map(|s| Space { name: s.into(), shown: false, screen: orbit_core::R::new(0.0, 0.0, 2560.0, 1440.0), tab: None, fallback: false });
        Win { hwnd, title: "x".into(), app: "x".into(), exe: "x".into(), rect: Default::default(), minimized: false, space }
    }

    #[test]
    fn windows_stand_by_workspace() {
        assert!(by_workspace(&[win(1, None)]).is_none());
        let wins = [win(1, None), win(2, Some("web")), win(3, Some("Workspace 10")), win(4, Some("Workspace 2")), win(5, Some("Workspace 10")), win(6, Some("Workspace 1 · Desktop"))];
        let got: Vec<_> = by_workspace(&wins).unwrap().into_iter().map(|s| (s.thing, s.shelf.unwrap().to_string())).collect();
        let want = [(6, "Workspace 1 · Desktop"), (4, "Workspace 2"), (5, "Workspace 10"), (3, "Workspace 10"), (2, "web"), (1, "Not tiled")];
        assert_eq!(got, want.map(|(h, s)| (Thing::Window(h), format!("space:{s}"))));
    }
}
