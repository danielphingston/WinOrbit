//! Pure logic for WinOrbit: camera motion, layout, search, config. No OS or GPU dependencies.
pub mod camera;
pub mod command;
pub mod config;
pub mod geom;
pub mod layout;
pub mod search;
pub mod theme;
pub mod typed;
pub mod vdf;

pub use camera::Camera;
pub use command::Command;
pub use config::{AltTabStyle, Config, Dock, Feel, Motion, Pin, Side, Target, TodoItem, View, WheelMode, Widget};
pub use geom::{ease_in_out, lerp, smooth, Spring, SpringRect, R, V2};
pub use theme::{Col, Theme};
