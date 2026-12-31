//! What the user has said about single files: which ones are favourites, and how they are turned. The files stay as they are.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub star: bool,
    /// Quarter turns to the right.
    #[serde(skip_serializing_if = "is_zero")]
    pub turn: u8,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Marks {
    files: BTreeMap<String, Mark>,
}

impl Marks {
    pub fn parse(src: &str) -> Result<Self, String> {
        toml::from_str(src).map_err(|e| e.to_string())
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).unwrap_or_default()
    }

    /// Windows does not tell upper and lower case apart.
    pub fn of(&self, path: &str) -> Mark {
        self.files.get(&path.to_lowercase()).copied().unwrap_or_default()
    }

    fn change(&mut self, path: &str, f: impl FnOnce(&mut Mark)) -> Mark {
        let mut m = self.of(path);
        f(&mut m);
        if m == Mark::default() {
            self.files.remove(&path.to_lowercase());
        } else {
            self.files.insert(path.to_lowercase(), m);
        }
        m
    }

    /// Makes it a favourite, or no longer one. Returns which.
    pub fn star(&mut self, path: &str) -> bool {
        self.change(path, |m| m.star = !m.star).star
    }

    pub fn turn(&mut self, path: &str, quarters: i32) -> u8 {
        self.change(path, |m| m.turn = (m.turn as i32 + quarters).rem_euclid(4) as u8).turn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_kept_and_forgotten_once_they_say_nothing() {
        let mut m = Marks::default();
        assert!(m.star(r"C:\Pictures\A.jpg"));
        assert_eq!((m.turn(r"C:\Pictures\a.JPG", 1), m.turn(r"C:\b.jpg", -1)), (1, 3));
        let mut back = Marks::parse(&m.to_toml()).unwrap();
        assert_eq!(back, m);
        assert_eq!(back.of(r"c:\pictures\a.jpg"), Mark { star: true, turn: 1 });
        assert!(!back.star(r"C:\Pictures\A.jpg"));
        back.turn(r"C:\Pictures\A.jpg", 3);
        back.turn(r"C:\b.jpg", 1);
        assert_eq!(back, Marks::default());
    }
}
