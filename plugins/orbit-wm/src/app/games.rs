//! Windows that fill the screen by themselves are not to be touched while they do. What is ours to do about them is here.
use orbit_wm::core::command::Command;
use orbit_wm::core::config::Bind;
use orbit_wm::core::keys;
use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;

use super::*;
use crate::sys::focus;
use crate::sys::windows::Sort;

#[link(name = "gdi32")]
unsafe extern "system" {
    /// TRUE while any device owns a video present source exclusively (d3dkmthk.h).
    fn D3DKMTCheckExclusiveOwnership() -> u8;
}

/// Many games open as a window and fill the screen some time later. A browser that does so for a video was there for longer.
const STARTING: Duration = Duration::from_secs(60);
/// Consecutive 500 ms ticks a game must stay non-fullscreen before being re-tiled (avoids mode-switch flicker).
const LEAVE_TICKS: u8 = 4;

fn owns_screen(quns: Option<i32>, kernel: bool) -> bool {
    kernel || quns == Some(3) // QUNS_RUNNING_D3D_FULL_SCREEN
}

/// True when `exe` / `title` belongs to an app that enumerates windows for screen sharing or capture.
/// Discord/WebRTC and OBS skip cloaked windows (`DWMWA_CLOAKED != 0`), so hidden workspace windows
/// are temporarily uncloaked at `HWND_BOTTOM` while one of these apps is in front.
pub(super) fn is_capture_app(exe: &str, title: &str) -> bool {
    let base = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base).to_ascii_lowercase();
    const APPS: &[&str] = &[
        "discord", "discordptb", "discordcanary", "vesktop", "armcord", "vencord",
        "obs64", "obs32", "obs", "streamlabs desktop", "streamlabs obs",
        "teams", "ms-teams", "zoom", "slack", "guilded", "medal", "parsec",
        "webex", "webexhost", "skype", "telegram", "whatsapp", "element", "signal",
    ];
    if APPS.contains(&stem.as_str()) {
        return true;
    }
    const BROWSERS: &[&str] = &["zen", "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc"];
    if BROWSERS.contains(&stem.as_str()) {
        let t = title.to_ascii_lowercase();
        return ["discord", "google meet", "microsoft teams", "zoom", "twitch", "streamyard"].iter().any(|k| t.contains(k));
    }
    false
}

/// True when a Direct3D game owns a display exclusively.
pub(super) fn exclusive_fullscreen() -> bool {
    let mut q = 0;
    let quns = unsafe { SHQueryUserNotificationState(&mut q) >= 0 }.then_some(q);
    owns_screen(quns, unsafe { D3DKMTCheckExclusiveOwnership() } != 0)
}

impl App {
    /// True when any fullscreen game is active, including `WS_EX_TOPMOST` games that `sort()` skips.
    pub(super) fn game_in_front(&self) -> bool {
        if exclusive_fullscreen() || self.model.playing() {
            return true;
        }
        let w = focus::front();
        if self.model.knows(w) { self.model.whole(w) } else { !focus::nobody() && w != self.window as Win && self.fills(w) }
    }

    /// Whether a window went from a window to the whole screen, or back, and is another sort of window now.
    pub(super) fn other_now(&mut self, w: Win, whole: bool) -> bool {
        if self.model.desktop_only(w) {
            return false;
        }
        if whole {
            // one that has come above all others while it is played is still the same, and so is one that was smaller for a
            // moment, as when its picture is set up anew: it would be made a tile, with a border, until it fills the screen again
            let less = !exclusive_fullscreen() && !self.fills(w);
            let hits = if less { self.less.filter(|l| l.0 == w).map_or(1, |l| l.1.saturating_add(1)) } else { 0 };
            self.less = (hits > 0).then_some((w, hits));
            if hits >= LEAVE_TICKS {
                self.less = None;
                crate::log(&format!("{} no longer fills the screen: tiled", crate::sys::windows::about(w).exe));
                return true;
            }
            return false;
        }
        self.less = None;
        let game = || self.came.get(&w).is_some_and(|c| c.1 || c.0.elapsed() < STARTING);
        !self.model.full(w) && (self.model.floats(w) || game()) && self.sort(w) == Sort::Whole
    }

    pub(super) fn screens(&mut self) {
        let now = screens::all();
        let same = |a: &Model| {
            a.monitors.len() == now.len()
                && a.monitors
                    .iter()
                    .zip(&now)
                    .all(|(a, b)| (a.id, a.full, a.work, a.work_no_bar, a.dpi) == (b.id, b.full, b.work, b.work_no_bar, b.dpi))
        };
        if same(&self.model) {
            return;
        }
        let told: Vec<String> = now.iter().map(|m| format!("{:?}", m.work)).collect();
        crate::log(&format!("the screens or the bars on them have changed: {}", told.join(", ")));
        // one that fills the screen by itself, by the old measure or the new, stays as it is. Forgetting where it was sent would
        // send it there again, out of the full screen
        let mut left: HashSet<Win> = self.sent.keys().copied().filter(|&w| self.busy(w)).collect();
        self.model.set_monitors(now);
        left.extend(self.sent.keys().copied().filter(|&w| self.busy(w)));
        self.sent.retain(|w, _| left.contains(w));
        self.apply(false);
    }

    /// In a full screen game the shortcut on the mouse is the game's, unless the config says otherwise.
    pub(super) fn mind_games(&mut self) {
        let game = !self.config.menu_in_games && self.game_in_front();
        if game != self.in_game {
            self.in_game = game;
            self.set_keys();
        }
    }

    /// Whether a shortcut is to be left to the game that is played.
    pub(super) fn for_the_game(&self, b: &Bind) -> bool {
        self.in_game && keys::mouse(b.vk) && b.run.contains(&Command::Menu)
    }

    /// True while a screen-sharing / capture app (Discord, OBS, Teams, Discord Web, etc.) is focused.
    pub(super) fn sharing_in_front(&self) -> bool {
        let check = |w: Win| {
            if w == 0 { return false; }
            let a = crate::sys::windows::about(w);
            is_capture_app(&a.exe, &a.title)
        };
        let front = focus::front();
        check(front) || check(crate::sys::windows::first_owner(front))
    }
}

#[cfg(test)]
mod tests {
    use super::{is_capture_app, owns_screen};

    #[test]
    fn exclusive_fullscreen_detects_d3d_and_kernel_ownership() {
        assert!(owns_screen(Some(3), false));
        assert!(owns_screen(Some(5), true));
        assert!(owns_screen(None, true));
        assert!(!owns_screen(Some(2), false));
        assert!(!owns_screen(Some(5), false));
    }

    #[test]
    fn detects_discord_capture_apps_and_browser_discord_tabs() {
        assert!(is_capture_app("Discord.exe", "Discord"));
        assert!(is_capture_app("DiscordPTB.exe", "General"));
        assert!(is_capture_app("obs64.exe", "OBS 30.2"));
        assert!(is_capture_app("zen.exe", "Discord | #gaming - Zen Browser"));
        assert!(is_capture_app("chrome.exe", "Google Meet - Standup"));
        assert!(!is_capture_app("zen.exe", "GitHub - WinOrbit"));
        assert!(!is_capture_app("code.exe", "apply.rs"));
    }
}
