//! Migration from the first prototype's `workspace.toml`.
use super::{Config, Pin, Target};

impl Config {
    /// Reads the first prototype's `workspace.toml`. Widgets and Steam games are dropped because WinOrbit
    /// discovers them itself; everything the user pinned is kept.
    pub fn from_v1(src: &str) -> Option<Self> {
        let v: toml::Value = toml::from_str(src).ok()?;
        let mut cfg = Self::default();
        if let Some(t) = v.get("theme_id").and_then(|t| t.as_str()) {
            cfg.theme = t.into();
        }
        if let Some(m) = v.get("view_mode").cloned().and_then(|m| m.try_into().ok()) {
            cfg.view = m;
        }
        for n in v.get("nodes")?.as_array()? {
            let (Some(title), Some(t)) = (n.get("title").and_then(|t| t.as_str()), n.get("target")) else {
                continue;
            };
            let s = |k: &str| t.get(k).and_then(|x| x.as_str()).map(str::to_string);
            let args = || {
                let a = t.get("args").and_then(|a| a.as_array());
                a.map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
            };
            let target = match t.get("type").and_then(|x| x.as_str()) {
                Some("folder") => s("path").map(|path| Target::Folder { path }),
                Some("app" | "game") => s("executable").map(|command| Target::Open { command, args: args() }),
                Some("url") => s("url").map(|command| Target::Open { command, args: vec![] }),
                Some("shortcut") if s("hotkey").is_some_and(|h| h.eq_ignore_ascii_case("win+alt+space")) => {
                    Some(Target::PowerToys)
                }
                Some("shortcut") => s("command").map(|command| Target::Open { command, args: vec![] }),
                _ => None,
            };
            if let Some(target) = target {
                cfg.pin(Pin { title: title.into(), target, group: None });
            }
        }
        Some(cfg)
    }
}
