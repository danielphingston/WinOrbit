//! Files under %APPDATA%\WinOrbit: config, user themes, log.
use std::fs;
use std::io::Write;

use orbit_core::theme::{parse_theme, NamedTheme};
use orbit_core::{Config, Marks};

use crate::sys::shell::{app_data, home};

/// Loads the config, migrating the first prototype's workspace. The second value is a message for the user.
pub fn load() -> (Config, Option<String>) {
    let dir = app_data();
    let path = dir.join("config.toml");
    if let Ok(src) = fs::read_to_string(&path) {
        return match Config::parse(&src) {
            Ok(c) => (c, None),
            Err(e) => {
                // Keep the broken file so a typo does not cost anyone their pins.
                let _ = fs::rename(&path, dir.join("config.broken.toml"));
                log(&format!("config.toml: {e}"));
                (Config::with_default_pins(&home()), Some("config.toml was invalid, kept as config.broken.toml".into()))
            }
        };
    }
    if let Some(c) = fs::read_to_string(dir.join("workspace.toml")).ok().and_then(|s| Config::from_v1(&s)) {
        return (c, Some("Imported your pins from the previous version".into()));
    }
    (Config::with_default_pins(&home()), None)
}

pub fn save(c: &Config) -> Result<(), String> {
    let dir = app_data();
    let tmp = dir.join("config.toml.tmp");
    fs::create_dir_all(&dir)
        .and_then(|_| fs::write(&tmp, c.to_toml()))
        .and_then(|_| fs::rename(&tmp, dir.join("config.toml")))
        .map_err(|e| format!("Could not save config: {e}"))
}

/// Bundled themes plus any `*.toml` in %APPDATA%\WinOrbit\themes.
pub fn themes() -> Vec<NamedTheme> {
    let bundled = [
        include_str!("../themes/helios.toml"),
        include_str!("../themes/liquid_glass.toml"),
        include_str!("../themes/minimal_nord.toml"),
    ];
    let mut v: Vec<NamedTheme> = bundled.iter().map(|s| parse_theme(s).expect("bundled themes are tested")).collect();
    for f in fs::read_dir(app_data().join("themes")).into_iter().flatten().flatten() {
        let Ok(src) = fs::read_to_string(f.path()) else { continue };
        match parse_theme(&src) {
            Ok(t) => {
                v.retain(|x| x.id != t.id);
                v.push(t);
            }
            Err(e) => log(&format!("{}: {e}", f.path().display())),
        }
    }
    v
}

/// Favourites and turned pictures. Kept apart from the config, which people edit and share.
pub fn marks() -> Marks {
    let Ok(src) = fs::read_to_string(app_data().join("photos.toml")) else { return Marks::default() };
    Marks::parse(&src).unwrap_or_else(|e| {
        let _ = fs::rename(app_data().join("photos.toml"), app_data().join("photos.broken.toml"));
        log(&format!("photos.toml: {e}"));
        Marks::default()
    })
}

pub fn save_marks(m: &Marks) -> Result<(), String> {
    let (dir, tmp) = (app_data(), app_data().join("photos.toml.tmp"));
    fs::create_dir_all(&dir)
        .and_then(|_| fs::write(&tmp, m.to_toml()))
        .and_then(|_| fs::rename(&tmp, dir.join("photos.toml")))
        .map_err(|e| format!("Could not save favourites: {e}"))
}

const MAX_LOG_BYTES: u64 = 1 << 20;

pub fn log(line: &str) {
    let dir = app_data();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("winorbit.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = fs::rename(&path, dir.join("winorbit.log.old"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{}] {line}", crate::sys::shell::unix(std::time::SystemTime::now()));
    }
}

pub fn log_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        log(&format!("panic: {p}"));
        default(p);
    }));
}

/// A windows-subsystem program has no console of its own; borrow the caller's for output.
pub fn attach_console() {
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
