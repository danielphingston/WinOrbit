//! The Windows shortcuts that Explorer normally provides, for when it is not running.
//!
//! They are registered hotkeys rather than part of the keyboard hook: a key that another
//! program already owns (PowerToys, a media player) stays with that program.
use windows::core::{w, Interface, PCSTR, PCWSTR};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as MediaSessions;
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::windows::{frame_rect, monitor_rects, outer_rect};
use orbit_core::R;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    Explorer,
    Run,
    Settings,
    Search,
    Desktop,
    MinimizeAll,
    Options,
    Snip,
    /// The whole screen, straight to a file.
    Screenshot,
    /// Opens this target.
    Open(&'static str),
    Tile(Tile),
    /// Steps up or down, or 0 to mute.
    Volume(i32),
    Media(Media),
    /// Opens the nth pin.
    Pin(usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tile {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Media {
    PlayPause,
    Next,
    Previous,
    Stop,
}

const NONE: HOT_KEY_MODIFIERS = HOT_KEY_MODIFIERS(0);

const KEYS: &[(HOT_KEY_MODIFIERS, VIRTUAL_KEY, Do, &str)] = &[
    (MOD_WIN, VK_E, Do::Explorer, "Win+E"),
    (MOD_WIN, VK_R, Do::Run, "Win+R"),
    (MOD_WIN, VK_I, Do::Settings, "Win+I"),
    (MOD_WIN, VK_S, Do::Search, "Win+S"),
    (MOD_WIN, VK_Q, Do::Search, "Win+Q"),
    (MOD_WIN, VK_D, Do::Desktop, "Win+D"),
    (MOD_WIN, VK_M, Do::MinimizeAll, "Win+M"),
    (MOD_WIN, VK_X, Do::Options, "Win+X"),
    (MOD_WIN, VK_P, Do::Open("DisplaySwitch.exe"), "Win+P"),
    (MOD_WIN, VK_U, Do::Open("ms-settings:easeofaccess"), "Win+U"),
    (MOD_WIN, VK_G, Do::Open("ms-gamebar:"), "Win+G"),
    (MOD_WIN, VK_LEFT, Do::Tile(Tile::Left), "Win+Left"),
    (MOD_WIN, VK_RIGHT, Do::Tile(Tile::Right), "Win+Right"),
    (MOD_WIN, VK_UP, Do::Tile(Tile::Up), "Win+Up"),
    (MOD_WIN, VK_DOWN, Do::Tile(Tile::Down), "Win+Down"),
    (HOT_KEY_MODIFIERS(MOD_WIN.0 | MOD_SHIFT.0), VK_S, Do::Snip, "Win+Shift+S"),
    (NONE, VK_SNAPSHOT, Do::Snip, "Print Screen"),
    (MOD_WIN, VK_SNAPSHOT, Do::Screenshot, "Win+Print Screen"),
    (NONE, VK_VOLUME_UP, Do::Volume(1), "Volume up"),
    (NONE, VK_VOLUME_DOWN, Do::Volume(-1), "Volume down"),
    (NONE, VK_VOLUME_MUTE, Do::Volume(0), "Mute"),
    (NONE, VK_MEDIA_PLAY_PAUSE, Do::Media(Media::PlayPause), "Play/pause"),
    (NONE, VK_MEDIA_NEXT_TRACK, Do::Media(Media::Next), "Next track"),
    (NONE, VK_MEDIA_PREV_TRACK, Do::Media(Media::Previous), "Previous track"),
    (NONE, VK_MEDIA_STOP, Do::Media(Media::Stop), "Stop"),
    (MOD_WIN, VK_1, Do::Pin(0), "Win+1"),
    (MOD_WIN, VK_2, Do::Pin(1), "Win+2"),
    (MOD_WIN, VK_3, Do::Pin(2), "Win+3"),
    (MOD_WIN, VK_4, Do::Pin(3), "Win+4"),
    (MOD_WIN, VK_5, Do::Pin(4), "Win+5"),
    (MOD_WIN, VK_6, Do::Pin(5), "Win+6"),
    (MOD_WIN, VK_7, Do::Pin(6), "Win+7"),
    (MOD_WIN, VK_8, Do::Pin(7), "Win+8"),
    (MOD_WIN, VK_9, Do::Pin(8), "Win+9"),
];

/// Registers the shortcuts that are not registered yet, given by index, and returns those
/// that belong to someone else.
pub fn register(hwnd: HWND, which: &[usize]) -> Vec<usize> {
    let taken = |&i: &usize| {
        let (mods, vk, what, _) = KEYS[i];
        // Holding a volume key should keep going; holding the others should not.
        let once = if matches!(what, Do::Volume(_)) { NONE } else { MOD_NOREPEAT };
        unsafe { RegisterHotKey(hwnd, i as i32 + 1, mods | once, vk.0 as u32) }.is_err()
    };
    which.iter().copied().filter(taken).collect()
}

pub fn all() -> Vec<usize> {
    (0..KEYS.len()).collect()
}

pub fn names(which: &[usize]) -> String {
    which.iter().map(|&i| KEYS[i].3).collect::<Vec<_>>().join(", ")
}

/// What a WM_HOTKEY with this id stands for.
pub fn action(id: usize) -> Option<Do> {
    KEYS.get(id.checked_sub(1)?).map(|k| k.2)
}

/// Windows' own Run dialog. Blocks until it is closed.
pub fn run_dialog() {
    type RunFileDlg = unsafe extern "system" fn(HWND, HICON, PCWSTR, PCWSTR, PCWSTR, u32);
    unsafe {
        // Exported by number only, unchanged since Windows 95.
        let Ok(lib) = LoadLibraryW(w!("shell32.dll")) else { return };
        if let Some(f) = GetProcAddress(lib, PCSTR(61 as _)) {
            let f: RunFileDlg = std::mem::transmute(f);
            f(HWND::default(), HICON::default(), PCWSTR::null(), PCWSTR::null(), PCWSTR::null(), 0);
        }
    }
}

/// Needs COM. Returns the new state for display.
pub fn volume(step: i32) -> Result<String, String> {
    let go = || unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let v: IAudioEndpointVolume = all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        match step {
            0 => v.SetMute(!v.GetMute()?.as_bool(), std::ptr::null())?,
            1.. => {
                v.SetMute(false, std::ptr::null())?;
                v.VolumeStepUp(std::ptr::null())?
            }
            _ => v.VolumeStepDown(std::ptr::null())?,
        }
        let level = v.GetMasterVolumeLevelScalar()? * 100.0;
        Ok(if v.GetMute()?.as_bool() { "Muted".into() } else { format!("Volume {level:.0}%") })
    };
    go().map_err(|e: windows::core::Error| format!("Could not change the volume: {}", e.message()))
}

pub fn media(what: Media) {
    let go = || -> windows::core::Result<()> {
        let s = MediaSessions::RequestAsync()?.get()?.GetCurrentSession()?;
        if s.as_raw().is_null() {
            return Ok(());
        }
        match what {
            Media::PlayPause => s.TryTogglePlayPauseAsync()?,
            Media::Next => s.TrySkipNextAsync()?,
            Media::Previous => s.TrySkipPreviousAsync()?,
            Media::Stop => s.TryStopAsync()?,
        }
        .get()
        .map(|_| ())
    };
    let _ = go(); // nothing is playing
}

pub fn minimize_all(windows: impl Iterator<Item = isize>) {
    for h in windows {
        unsafe {
            let _ = ShowWindowAsync(HWND(h as _), SW_MINIMIZE);
        }
    }
}

/// Win+arrow: halves, maximise, restore and minimise. Waits for the window, which may be stuck.
pub fn tile(h: isize, to: Tile) {
    let h = HWND(h as _);
    unsafe {
        let style = WINDOW_STYLE(GetWindowLongW(h, GWL_STYLE) as u32);
        if h.is_invalid() || !style.contains(WS_CAPTION) {
            return;
        }
        let zoomed = IsZoomed(h).as_bool();
        let show = |how| {
            let _ = ShowWindowAsync(h, how);
        };
        match to {
            Tile::Up if style.contains(WS_MAXIMIZEBOX) => show(SW_MAXIMIZE),
            Tile::Down if zoomed => show(SW_RESTORE),
            Tile::Down => show(SW_MINIMIZE),
            Tile::Left | Tile::Right if style.contains(WS_THICKFRAME) => {
                if zoomed {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let (Some(outer), Some(seen)) = (outer_rect(h), frame_rect(h)) else { return };
                let r = around(half(monitor_rects(h).1, to), outer, seen);
                let how = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                let _ = SetWindowPos(h, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, how);
            }
            _ => {}
        }
    }
}

fn half(work: R, to: Tile) -> R {
    let w = (work.w / 2.0).round();
    if to == Tile::Left { R::new(work.x, work.y, w, work.h) } else { R::new(work.x + w, work.y, work.w - w, work.h) }
}

/// The window rect whose visible frame is `want`, given both for the current position.
/// Windows have invisible resize borders that would otherwise show as gaps.
fn around(want: R, outer: R, seen: R) -> R {
    R::new(
        want.x - (seen.x - outer.x),
        want.y - (seen.y - outer.y),
        want.w + outer.w - seen.w,
        want.h + outer.h - seen.h,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_is_listed_once() {
        for (i, a) in KEYS.iter().enumerate() {
            assert!(KEYS[i + 1..].iter().all(|b| (a.0, a.1) != (b.0, b.1)), "{}", a.3);
        }
        assert_eq!((action(0), action(1), action(KEYS.len() + 1)), (None, Some(Do::Explorer), None));
    }

    #[test]
    fn halves_meet_without_a_gap() {
        let work = R::new(0.0, 24.0, 2561.0, 1416.0);
        let (l, r) = (half(work, Tile::Left), half(work, Tile::Right));
        assert!(l.right() == r.x && r.right() == work.right() && l.y == 24.0);
        // 7 px invisible border on three sides.
        let w = around(l, R::new(93.0, 100.0, 514.0, 307.0), R::new(100.0, 100.0, 500.0, 300.0));
        assert_eq!(w, R::new(-7.0, 24.0, l.w + 14.0, l.h + 7.0));
    }
}
