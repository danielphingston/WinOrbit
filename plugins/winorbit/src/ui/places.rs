//! Fixed destinations: the key places next to the hub and the pages of Windows Settings.
use orbit_core::Target;

use crate::data::loader::ImgSrc;

pub struct Place {
    pub title: &'static str,
    /// Shown under the title and searched, so it lists words people would type.
    pub words: &'static str,
    pub target: Target,
    pub icon: ImgSrc,
}

fn open(command: &str) -> Target {
    Target::Open { command: command.into(), args: vec![] }
}

pub fn file_explorer() -> Target {
    // Opens "This PC", also while Explorer is not the shell.
    open("shell:MyComputerFolder")
}

pub fn settings() -> Target {
    open("ms-settings:")
}

pub fn task_manager() -> Target {
    open("taskmgr.exe")
}

/// `home` is the user's profile folder.
pub fn places(home: &str) -> Vec<Place> {
    let app = |title, words, command: &str, glyph| Place { title, words, target: open(command), icon: ImgSrc::Glyph(glyph) };
    let folder = |title, name: &str, glyph| Place {
        title,
        words: "",
        target: Target::Folder { path: format!(r"{home}\{name}") },
        icon: ImgSrc::Glyph(glyph),
    };
    vec![
        Place { title: "File Explorer", words: "This PC, drives, files", target: file_explorer(), icon: ImgSrc::Glyph('\u{EC50}') },
        Place { title: "Settings", words: "Windows settings", target: settings(), icon: ImgSrc::Glyph('\u{E713}') },
        app("Terminal", "Command line, PowerShell", "wt.exe", '\u{E756}'),
        Place { title: "Task Manager", words: "Processes, performance", target: task_manager(), icon: ImgSrc::Glyph('\u{E9D9}') },
        folder("Desktop", "Desktop", '\u{E7F4}'),
        folder("Documents", "Documents", '\u{E8A5}'),
        folder("Downloads", "Downloads", '\u{E896}'),
        folder("Pictures", "Pictures", '\u{E8B9}'),
        app("Recycle Bin", "Deleted files", "shell:RecycleBinFolder", '\u{E74D}'),
        app("Control Panel", "Classic settings", "control.exe", '\u{E770}'),
    ]
}

/// Pages of the Settings app.
pub fn settings_pages() -> Vec<Place> {
    const PAGES: [(&str, &str, &str, char); 20] = [
        ("Display", "Resolution, scale, HDR, refresh rate, monitors", "display", '\u{E7F4}'),
        ("Sound", "Volume, speakers, microphone, audio", "sound", '\u{E767}'),
        ("Bluetooth", "Devices, headphones, pair", "bluetooth", '\u{E702}'),
        ("Network", "Wi-Fi, Ethernet, internet, IP address", "network-status", '\u{E774}'),
        ("Windows Update", "Updates, restart", "windowsupdate", '\u{E895}'),
        ("Personalisation", "Wallpaper, background, colours, themes", "personalization", '\u{E771}'),
        ("Installed apps", "Uninstall, programs, features", "appsfeatures", '\u{E71D}'),
        ("Default apps", "Browser, file types", "defaultapps", '\u{E8FB}'),
        ("Startup apps", "Autostart, sign-in", "startupapps", '\u{E7B5}'),
        ("Notifications", "Do not disturb, focus", "notifications", '\u{EA8F}'),
        ("Power", "Sleep, screen timeout, battery", "powersleep", '\u{E7E8}'),
        ("Storage", "Disk space, clean up", "storagesense", '\u{EDA2}'),
        ("Graphics", "GPU, hardware acceleration", "display-advancedgraphics", '\u{E950}'),
        ("Game Mode", "Gaming, Game Bar, captures", "gaming-gamemode", '\u{E7FC}'),
        ("Mouse", "Pointer speed, scrolling", "mousetouchpad", '\u{E962}'),
        ("Language", "Keyboard layout, region, input", "regionlanguage", '\u{E765}'),
        ("Date and time", "Clock, time zone", "dateandtime", '\u{E823}'),
        ("Privacy", "Permissions, camera, microphone, location", "privacy", '\u{E72E}'),
        ("Accounts", "Sign-in options, password, PIN", "signinoptions", '\u{E77B}'),
        ("About", "PC name, Windows version, specifications", "about", '\u{E946}'),
    ];
    PAGES
        .iter()
        .map(|&(title, words, page, glyph)| Place {
            title,
            words,
            target: open(&format!("ms-settings:{page}")),
            icon: ImgSrc::Glyph(glyph),
        })
        .collect()
}
