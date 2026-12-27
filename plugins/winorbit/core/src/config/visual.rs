//! How home moves to what the PC plays.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Visual {
    pub effect: Effect,
    /// Where the ring has its colours from. The wallpaper always glows in its own.
    pub colours: Colours,
    pub strength: Strength,
    /// Slow movement only, and nothing that flashes on the beat.
    pub calm: bool,
    /// Only while a program that Windows knows as a player is playing: no games, calls or notifications.
    pub players_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    Off,
    /// Bars around the clock.
    Ring,
    /// The bright parts of the wallpaper glow.
    Wallpaper,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Colours {
    #[default]
    Wallpaper,
    Theme,
    /// The cover of the album that plays.
    Cover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    #[default]
    Subtle,
    Normal,
    Strong,
}

impl Visual {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Effect {
    pub const ALL: [Effect; 4] = [Effect::Off, Effect::Ring, Effect::Wallpaper, Effect::Both];

    pub fn label(self) -> &'static str {
        match self {
            Effect::Off => "Off",
            Effect::Ring => "Ring around the clock",
            Effect::Wallpaper => "Living wallpaper",
            Effect::Both => "Ring and wallpaper",
        }
    }

    pub fn ring(self) -> bool {
        matches!(self, Effect::Ring | Effect::Both)
    }

    pub fn wallpaper(self) -> bool {
        matches!(self, Effect::Wallpaper | Effect::Both)
    }
}

impl Colours {
    pub const ALL: [Colours; 3] = [Colours::Wallpaper, Colours::Theme, Colours::Cover];

    pub fn label(self) -> &'static str {
        match self {
            Colours::Wallpaper => "From the wallpaper",
            Colours::Theme => "From the theme",
            Colours::Cover => "From the album cover",
        }
    }
}

impl Strength {
    pub const ALL: [Strength; 3] = [Strength::Subtle, Strength::Normal, Strength::Strong];

    pub fn label(self) -> &'static str {
        match self {
            Strength::Subtle => "Subtle",
            Strength::Normal => "Normal",
            Strength::Strong => "Strong",
        }
    }

    pub fn amount(self) -> f64 {
        match self {
            Strength::Subtle => 0.55,
            Strength::Normal => 0.8,
            Strength::Strong => 1.15,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    #[test]
    fn it_is_off_until_chosen_and_survives_saving() {
        assert_eq!(Config::default().visualiser.effect, Effect::Off);
        let v = Visual { effect: Effect::Both, colours: Colours::Cover, strength: Strength::Strong, calm: true, players_only: true };
        let text = toml::to_string(&Config { visualiser: v, ..Default::default() }).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap().visualiser, v);
        assert!(!toml::to_string(&Config::default()).unwrap().contains("visualiser"));
    }
}
