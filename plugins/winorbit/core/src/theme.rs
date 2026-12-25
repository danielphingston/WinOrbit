use serde::Deserialize;

pub type Col = [f32; 4];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub bg: Col,
    pub grid: Col,
    pub ring: Col,
    pub card: Col,
    pub card_hi: Col,
    pub border: Col,
    pub text: Col,
    pub text2: Col,
    pub muted: Col,
    pub accent: Col,
    pub accent2: Col,
    pub accent3: Col,
    pub ok: Col,
    pub warn: Col,
    pub err: Col,
}

impl Theme {
    /// Colour-wise blend, used to cross-fade theme switches.
    pub fn lerp(&self, o: &Theme, t: f32) -> Theme {
        let m = |a: Col, b: Col| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
        Theme {
            bg: m(self.bg, o.bg),
            grid: m(self.grid, o.grid),
            ring: m(self.ring, o.ring),
            card: m(self.card, o.card),
            card_hi: m(self.card_hi, o.card_hi),
            border: m(self.border, o.border),
            text: m(self.text, o.text),
            text2: m(self.text2, o.text2),
            muted: m(self.muted, o.muted),
            accent: m(self.accent, o.accent),
            accent2: m(self.accent2, o.accent2),
            accent3: m(self.accent3, o.accent3),
            ok: m(self.ok, o.ok),
            warn: m(self.warn, o.warn),
            err: m(self.err, o.err),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NamedTheme {
    pub id: String,
    pub name: String,
    pub theme: Theme,
}

#[derive(Deserialize)]
struct File {
    id: String,
    name: String,
    colors: Colors,
}

#[derive(Deserialize)]
struct Colors {
    bg_primary: String,
    bg_grid: String,
    ring_stroke: String,
    card_bg: String,
    card_bg_focused: String,
    card_border: String,
    text_primary: String,
    text_secondary: String,
    text_muted: String,
    accent_primary: String,
    accent_secondary: String,
    accent_tertiary: String,
    status_ok: String,
    status_warn: String,
    status_err: String,
}

pub fn parse_hex(s: &str) -> Option<Col> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
    Some([b(0)?, b(2)?, b(4)?, 1.0])
}

pub fn parse_theme(toml_src: &str) -> Result<NamedTheme, String> {
    let f: File = toml::from_str(toml_src).map_err(|e| e.to_string())?;
    let c = |s: &str| parse_hex(s).ok_or_else(|| format!("bad colour {s:?} in theme {}", f.id));
    let k = &f.colors;
    let theme = Theme {
        bg: c(&k.bg_primary)?,
        grid: c(&k.bg_grid)?,
        ring: c(&k.ring_stroke)?,
        card: c(&k.card_bg)?,
        card_hi: c(&k.card_bg_focused)?,
        border: c(&k.card_border)?,
        text: c(&k.text_primary)?,
        text2: c(&k.text_secondary)?,
        muted: c(&k.text_muted)?,
        accent: c(&k.accent_primary)?,
        accent2: c(&k.accent_secondary)?,
        accent3: c(&k.accent_tertiary)?,
        ok: c(&k.status_ok)?,
        warn: c(&k.status_warn)?,
        err: c(&k.status_err)?,
    };
    Ok(NamedTheme { id: f.id, name: f.name, theme })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_themes_parse() {
        for src in [
            include_str!("../../themes/helios.toml"),
            include_str!("../../themes/liquid_glass.toml"),
            include_str!("../../themes/minimal_nord.toml"),
        ] {
            parse_theme(src).unwrap();
        }
    }
}
