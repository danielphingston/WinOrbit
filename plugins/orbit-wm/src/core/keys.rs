//! The names of keys in the config file, as i3 has them, for a US keyboard.
pub const ALT: u8 = 1;
pub const CTRL: u8 = 2;
pub const SHIFT: u8 = 4;
pub const WIN: u8 = 8;
/// The mouse wheel, away from the user and towards them. X calls these buttons 4 and 5; Windows has no key codes for them.
pub const WHEEL_UP: u16 = 0x104;
pub const WHEEL_DOWN: u16 = 0x105;

/// The right mouse button, X's button 3.
pub const RIGHT_BUTTON: u16 = 0x103;

/// Whether it is on the mouse.
pub fn mouse(vk: u16) -> bool {
    wheel(vk) || vk == RIGHT_BUTTON
}

pub fn wheel(vk: u16) -> bool {
    matches!(vk, WHEEL_UP | WHEEL_DOWN)
}

/// `$mod+Shift+Left`, with the variables already filled in.
pub fn parse(combo: &str) -> Result<(u8, u16), String> {
    let (mut mods, mut key) = (0, None);
    for part in combo.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "mod4" | "super" | "win" => mods |= WIN,
            "mod1" | "alt" => mods |= ALT,
            "ctrl" | "control" => mods |= CTRL,
            "shift" => mods |= SHIFT,
            name => {
                let vk = code(name).ok_or_else(|| format!("no key is called \"{part}\""))?;
                if key.replace(vk).is_some() {
                    return Err(format!("two keys in \"{combo}\""));
                }
            }
        }
    }
    key.map(|k| (mods, k)).ok_or_else(|| format!("no key in \"{combo}\""))
}

fn code(name: &str) -> Option<u16> {
    if let [c] = name.as_bytes() {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase() as u16);
        }
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then(|| 0x6F + n);
    }
    if let Some(n) = name.strip_prefix("kp_").and_then(|n| n.parse::<u16>().ok()) {
        return (n < 10).then(|| 0x60 + n);
    }
    NAMES.iter().find(|n| n.0 == name).map(|n| n.1)
}

/// Keys that have a name, the usual one first.
const NAMES: &[(&str, u16)] = &[
    ("button3", RIGHT_BUTTON),
    ("button4", WHEEL_UP),
    ("button5", WHEEL_DOWN),
    ("return", 0x0D),
    ("enter", 0x0D),
    ("kp_enter", 0x0D),
    ("space", 0x20),
    ("tab", 0x09),
    ("escape", 0x1B),
    ("esc", 0x1B),
    ("backspace", 0x08),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("prior", 0x21),
    ("page_up", 0x21),
    ("pageup", 0x21),
    ("next", 0x22),
    ("page_down", 0x22),
    ("pagedown", 0x22),
    ("end", 0x23),
    ("home", 0x24),
    ("print", 0x2C),
    ("insert", 0x2D),
    ("delete", 0x2E),
    ("pause", 0x13),
    ("menu", 0x5D),
    ("kp_multiply", 0x6A),
    ("kp_add", 0x6B),
    ("kp_subtract", 0x6D),
    ("kp_decimal", 0x6E),
    ("kp_divide", 0x6F),
    ("semicolon", 0xBA),
    ("equal", 0xBB),
    ("plus", 0xBB),
    ("comma", 0xBC),
    ("minus", 0xBD),
    ("period", 0xBE),
    ("slash", 0xBF),
    ("grave", 0xC0),
    ("bracketleft", 0xDB),
    ("backslash", 0xDC),
    ("bracketright", 0xDD),
    ("apostrophe", 0xDE),
];

/// How a shortcut is called in a menu, as `Win+Shift+Q`.
pub fn name(mods: u8, vk: u16) -> String {
    let mut out = String::new();
    for (bit, name) in [(WIN, "Win+"), (CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
        if mods & bit != 0 {
            out += name;
        }
    }
    out + &match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        WHEEL_UP => "wheel up".into(),
        WHEEL_DOWN => "wheel down".into(),
        RIGHT_BUTTON => "right click".into(),
        0xBA..=0xDE => typed(vk).to_string(),
        _ => {
            let name = NAMES.iter().find(|n| n.1 == vk).map_or("?", |n| n.0);
            name[..1].to_uppercase() + &name[1..].replace('_', " ")
        }
    }
}

fn typed(vk: u16) -> char {
    match vk {
        0xBA => ';',
        0xBB => '=',
        0xBC => ',',
        0xBD => '-',
        0xBE => '.',
        0xBF => '/',
        0xC0 => '`',
        0xDB => '[',
        0xDC => '\\',
        0xDD => ']',
        _ => '\'',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_are_read() {
        assert_eq!(parse("Mod4+1"), Ok((WIN, 0x31)));
        assert_eq!(parse("Mod4+Shift+q"), Ok((WIN | SHIFT, 0x51)));
        assert_eq!(parse("Escape"), Ok((0, 0x1B)));
        assert_eq!(parse("Mod1+F12"), Ok((ALT, 0x7B)));
        for (combo, want) in [("Mod4+Shift+q", "Win+Shift+Q"), ("Mod4+backslash", "Win+\\"), ("Mod4+F5", "Win+F5"), ("Mod4+Ctrl+space", "Win+Ctrl+Space"), ("Mod4+button3", "Win+right click"), ("Mod4+Prior", "Win+Prior")] {
            let (mods, vk) = parse(combo).unwrap();
            assert_eq!(name(mods, vk), want);
        }
        assert!(parse("Mod4+foo").is_err() && parse("Mod4").is_err() && parse("a+b").is_err());
    }
}
