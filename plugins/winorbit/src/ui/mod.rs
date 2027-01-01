//! The map: model, motion and drawing. Knows nothing about real windows or the message loop.
pub mod assets;
mod assets_budget;
mod block_menu;
pub mod card_drag;
pub mod cards;
pub mod hub;
mod guide;
pub mod hud;
pub mod map;
pub mod menu;
mod menu_place;
mod options;
pub mod palette;
pub mod photo_viewer;
mod pills;
pub mod pin_menu;
pub mod power;
pub mod places;
pub mod pulse;
pub mod reader;
mod status;
pub mod tray_popup;
pub mod widgets;
mod wings;
pub mod world;

use orbit_core::Col;

/// Colour with its alpha multiplied.
pub fn a(c: Col, alpha: f64) -> Col {
    [c[0], c[1], c[2], c[3] * alpha as f32]
}

pub fn bytes(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 10.0 {
        format!("{v:.0} {}", U[i])
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// "5m ago". Empty for unknown times.
pub fn ago(now: i64, t: i64) -> String {
    if t <= 0 {
        return String::new();
    }
    match (now - t).max(0) {
        0..=59 => "just now".into(),
        s @ 60..=3599 => format!("{}m ago", s / 60),
        s @ 3600..=86399 => format!("{}h ago", s / 3600),
        s @ 86400..=5184000 => format!("{}d ago", s / 86400),
        s @ 5184001..=31535999 => format!("{}mo ago", s / 2592000),
        s => format!("{}y ago", s / 31536000),
    }
}

pub fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!((bytes(0), bytes(1023), bytes(1536), bytes(1 << 34)), ("0 B".into(), "1.0 KB".into(), "1.5 KB".into(), "16 GB".into()));
        assert_eq!((ago(100, 0), ago(100, 90), ago(7300, 1)), ("".into(), "just now".into(), "2h ago".into()));
        assert_eq!((plural(1, "file"), plural(3, "file")), ("1 file".into(), "3 files".into()));
    }
}
