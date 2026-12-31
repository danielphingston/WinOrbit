//! Extensible side widgets (sticky notes, to-do lists, etc.) stored in `config.toml`.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Config, Side};

/// One checklist entry inside a checklist-style widget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    #[serde(default)]
    pub done: bool,
    pub text: String,
}

/// Persisted state of a Home widget placed on the left or right of Home.
///
/// `kind` is an open-ended string key matching a registered `HomeWidget` implementation
/// (e.g. `"note"`, `"todo"`), and `extra` holds arbitrary per-widget metadata so new
/// widget types need no config-schema changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub id: String,
    pub kind: String,
    pub side: Side,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<TodoItem>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, String>,
}

impl Config {
    /// Adds a new widget of `kind` to `side` with a unique id and returns that id.
    pub fn add_widget(&mut self, kind: impl Into<String>, side: Side, title: impl Into<String>) -> String {
        let kind = kind.into();
        let mut n = 1usize;
        let id = loop {
            let candidate = format!("{kind}-{n}");
            if !self.widgets.iter().any(|w| w.id == candidate) {
                break candidate;
            }
            n += 1;
        };
        self.widgets.push(Widget {
            id: id.clone(),
            kind,
            side,
            title: title.into(),
            text: String::new(),
            items: vec![],
            extra: BTreeMap::new(),
        });
        id
    }

    pub fn remove_widget(&mut self, id: &str) -> bool {
        let before = self.widgets.len();
        self.widgets.retain(|w| w.id != id);
        let key = format!("widget:{id}");
        self.hidden.retain(|h| h != &key);
        for m in self.placed.values_mut() {
            m.remove(&key);
        }
        self.widgets.len() != before
    }

    pub fn move_widget_side(&mut self, id: &str, side: Side) -> bool {
        let Some(w) = self.widgets.iter_mut().find(|w| w.id == id) else { return false };
        if w.side == side {
            return false;
        }
        w.side = side;
        let key = format!("widget:{id}");
        for m in self.placed.values_mut() {
            m.remove(&key);
        }
        true
    }

    pub fn widget(&self, id: &str) -> Option<&Widget> {
        self.widgets.iter().find(|w| w.id == id)
    }

    pub fn widget_mut(&mut self, id: &str) -> Option<&mut Widget> {
        self.widgets.iter_mut().find(|w| w.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_add_move_remove_and_round_trip_in_toml() {
        let mut c = Config::default();
        let id1 = c.add_widget("note", Side::Right, "Sticky Note");
        let id2 = c.add_widget("note", Side::Left, "Scratchpad");
        let id3 = c.add_widget("todo", Side::Right, "To-Do");
        assert_eq!((id1.as_str(), id2.as_str(), id3.as_str()), ("note-1", "note-2", "todo-1"));
        c.widget_mut(&id1).unwrap().text = "Remember milk".into();
        c.widget_mut(&id3).unwrap().items.push(TodoItem { done: false, text: "Ship release".into() });
        assert!(c.move_widget_side(&id1, Side::Left));
        assert!(!c.move_widget_side(&id1, Side::Left));
        let parsed = Config::parse(&c.to_toml()).unwrap();
        assert_eq!(parsed, c);
        assert!(c.remove_widget(&id2));
        assert_eq!(c.widgets.len(), 2);
    }
}
