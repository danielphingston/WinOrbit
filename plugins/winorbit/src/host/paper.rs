//! Keeps the wallpaper up to date: Windows can get another one, and programs save a new picture under the old name.
use std::time::SystemTime;

use orbit_core::Config;

use super::Host;
use crate::data::loader::Msg;
use crate::sys::settings::windows_wallpaper;

/// The wallpaper as it was found on the disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Paper {
    /// That of Windows.
    windows: Option<String>,
    path: Option<String>,
    /// When the file changed and how long it is. None: it was not there.
    stamp: Option<(SystemTime, u64)>,
}

/// Whether home shows what Windows shows. Settings from before this was asked have the same picture then.
pub fn follows(cfg: &Config, windows: Option<&str>) -> bool {
    let same = || cfg.wallpaper.as_deref().zip(windows).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    cfg.wallpaper_follows.unwrap_or_else(same)
}

/// Which picture home should have.
fn wanted(cfg: &Config, windows: Option<&str>) -> Option<String> {
    // Windows with a plain colour has no picture: the last one stays
    windows.filter(|_| follows(cfg, windows)).map(String::from).or(cfg.wallpaper.clone())
}

impl Host {
    /// Looks at the file in the background, as it can be on a slow drive.
    pub(super) fn look_at_wallpaper(&self) {
        let cfg = Config { wallpaper: self.map.cfg.wallpaper.clone(), wallpaper_follows: self.map.cfg.wallpaper_follows, ..Default::default() };
        if cfg.wallpaper.is_none() && cfg.wallpaper_follows != Some(true) {
            return;
        }
        self.map.assets.loader.task(move || {
            let windows = windows_wallpaper();
            let path = wanted(&cfg, windows.as_deref());
            let file = path.as_ref().and_then(|p| std::fs::metadata(p).ok());
            let stamp = file.and_then(|m| Some((m.modified().ok()?, m.len())));
            Msg::Paper(Paper { windows, path, stamp })
        });
    }

    pub(super) fn wallpaper_seen(&mut self, now: Paper) {
        let cfg = &self.map.cfg;
        let follows = follows(cfg, now.windows.as_deref());
        // the user may have picked another one while we looked
        let path = wanted(cfg, now.windows.as_deref());
        if path != now.path {
            return;
        }
        if path != cfg.wallpaper || (cfg.wallpaper_follows.is_none() && path.is_some()) {
            // not something to undo: the user did it elsewhere
            self.map.cfg.wallpaper_follows = Some(follows);
            self.map.cfg.wallpaper = path;
            self.config_changed();
            self.refresh_options();
        }
        let before = self.paper.replace(now.clone());
        if before.is_some_and(|b| b.path == now.path && b.stamp != now.stamp) && now.stamp.is_some() {
            if let Some(p) = &now.path {
                self.map.assets.reload(p);
                self.map.pulse.paper = None;
                self.map.resync();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(path: Option<&str>, wallpaper_follows: Option<bool>) -> Config {
        Config { wallpaper: path.map(Into::into), wallpaper_follows, ..Default::default() }
    }

    #[test]
    fn home_follows_windows_only_if_asked_to() {
        let new = Some("new.png");
        assert_eq!(wanted(&cfg(Some("old.png"), Some(true)), new).as_deref(), new);
        assert_eq!(wanted(&cfg(Some("old.png"), Some(false)), new).as_deref(), Some("old.png"));
        // a plain colour
        assert_eq!(wanted(&cfg(Some("old.png"), Some(true)), None).as_deref(), Some("old.png"));
        assert_eq!(wanted(&cfg(None, None), new), None);
    }

    #[test]
    fn older_settings_follow_if_they_have_the_picture_of_windows() {
        assert!(follows(&cfg(Some(r"C:\A.png"), None), Some(r"c:\a.png")));
        assert!(!follows(&cfg(Some("mine.png"), None), Some("a.png")));
        assert!(!follows(&cfg(None, None), None));
    }
}
