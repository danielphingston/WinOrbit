//! The settings with a fixed set of choices: view, motion, wheel and Alt+Tab style.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Stellar,
    Matrix,
    Spectra,
}

impl View {
    pub const ALL: [View; 3] = [View::Stellar, View::Matrix, View::Spectra];
    pub fn label(self) -> &'static str {
        match self {
            View::Stellar => "Stellar",
            View::Matrix => "Matrix",
            View::Spectra => "Spectra",
        }
    }
}

/// How everything on the map moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// Slow and flat: little zooming out on the way.
    Calm,
    #[default]
    Smooth,
    Snappy,
    /// Nothing travels; views change at once.
    Off,
}

/// Motion settings in the units the animations use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feel {
    /// Flight speed factor. Infinite when motion is off.
    pub flight: f64,
    /// How far flights back out while travelling (van Wijk's rho).
    pub swoop: f64,
    /// Spring stiffness of wheel zoom.
    pub zoom: f64,
    /// Spring stiffness of cards moving into place.
    pub cards: f64,
}

impl Motion {
    pub const ALL: [Motion; 4] = [Motion::Calm, Motion::Smooth, Motion::Snappy, Motion::Off];
    pub fn label(self) -> &'static str {
        match self {
            Motion::Calm => "Calm",
            Motion::Smooth => "Smooth",
            Motion::Snappy => "Snappy",
            Motion::Off => "Off",
        }
    }
    pub fn feel(self, speed: f64) -> Feel {
        let k = speed.clamp(MIN_TUNE, MAX_TUNE);
        let f = |flight, swoop, zoom: f64, cards: f64| Feel { flight: flight * k, swoop, zoom: zoom * k, cards: cards * k };
        match self {
            Motion::Calm => f(0.7, 0.95, 11.0, 9.0),
            Motion::Smooth => f(1.0, 1.35, 17.0, 13.0),
            Motion::Snappy => f(1.7, 1.35, 28.0, 22.0),
            Motion::Off => Feel { flight: f64::INFINITY, swoop: 1.35, zoom: 1e4, cards: 1e4 },
        }
    }
}

/// Limits for the speed and wheel multipliers.
pub const MIN_TUNE: f64 = 0.4;
pub const MAX_TUNE: f64 = 2.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WheelMode {
    #[default]
    Free,
    /// Zooms freely, then glides to the nearest view: home, a block, a shelf or a card.
    Settle,
    /// Every notch goes one view further in or out.
    Step,
}

impl WheelMode {
    pub const ALL: [WheelMode; 3] = [WheelMode::Free, WheelMode::Settle, WheelMode::Step];
    pub fn label(self) -> &'static str {
        match self {
            WheelMode::Free => "Free",
            WheelMode::Settle => "Settle on the nearest view",
            WheelMode::Step => "One view per notch",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AltTabStyle {
    /// The windows fade in where they are and fade out again. Nothing travels.
    #[default]
    Fade,
    /// Pull back from the current app and dive into the chosen one.
    Fly,
    Instant,
}

impl AltTabStyle {
    pub const ALL: [AltTabStyle; 3] = [AltTabStyle::Fade, AltTabStyle::Fly, AltTabStyle::Instant];
    pub fn label(self) -> &'static str {
        match self {
            AltTabStyle::Fade => "Fade",
            AltTabStyle::Fly => "Fly",
            AltTabStyle::Instant => "Instant",
        }
    }
}

/// Whose size the controls have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    /// That of what was used last.
    #[default]
    Auto,
    Touch,
    Mouse,
}

impl Input {
    pub const ALL: [Input; 3] = [Input::Auto, Input::Touch, Input::Mouse];
    pub fn label(self) -> &'static str {
        match self {
            Input::Auto => "Whatever is used last",
            Input::Touch => "Always for fingers",
            Input::Mouse => "Always for the mouse",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faster_presets_are_faster() {
        let f = |m: Motion| m.feel(1.0).flight;
        assert!(f(Motion::Calm) < f(Motion::Smooth) && f(Motion::Smooth) < f(Motion::Snappy));
        assert!(Motion::Smooth.feel(99.0).flight <= MAX_TUNE);
    }
}
