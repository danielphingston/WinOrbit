//! Extensible Home widgets (sticky notes, to-do lists, and future widgets) placed on the left or right of Home.
//!
//! To add a new widget type:
//! 1. Implement [`HomeWidget`] in a new submodule here.
//! 2. Add a static instance to [`REGISTRY`].
//!
//! Everything else (Left/Right add menus, block layout, right-click menu, persistence, and inline editing) follows automatically.
mod note;
mod todo;

use std::sync::Arc;

use orbit_core::{Command, Config, Side, Theme, Widget, R, V2};

use super::cards::Hit;
use super::hud::Action;
use crate::sys::gfx::Gfx;
use crate::sys::menu::{item, Entry};

/// Interactive actions emitted by widget controls.
#[derive(Debug, Clone, PartialEq)]
pub enum WidgetAct {
    Focus(Arc<str>),
    Toggle(Arc<str>, usize),
    DeleteItem(Arc<str>, usize),
    ClearDone(Arc<str>),
    MoveSide(Arc<str>, Side),
    Remove(Arc<str>),
}

/// Editing keys forwarded to the currently focused widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetKey {
    Enter,
    Backspace,
    Escape,
}

/// Drawing context passed to [`HomeWidget::draw`].
pub struct DrawCtx<'a> {
    pub g: &'a mut Gfx,
    pub t: Theme,
    pub s: f64,
    pub z: f64,
    pub pointer: V2,
    pub focused: bool,
    pub draft: &'a str,
    pub hits: &'a mut Vec<Hit>,
}

/// Interface implemented by every special Home widget.
pub trait HomeWidget: Sync {
    /// Stable type key saved in `config.toml` (e.g. `"note"`, `"todo"`).
    fn kind(&self) -> &'static str;
    /// Name shown in "Add widget" menus.
    fn label(&self) -> &'static str;
    /// Default title for a newly created instance.
    fn default_title(&self) -> &'static str;
    /// Layout share in the left or right column.
    fn weight(&self) -> f64 {
        0.85
    }
    /// Short status note shown on the right side of the widget's header.
    fn note(&self, w: &Widget) -> String;
    /// Renders the widget's body inside `body` (screen coordinates) and pushes clickable [`Hit`]s.
    fn draw(&self, ctx: &mut DrawCtx<'_>, w: &Widget, body: R);
    /// Handles a typed character while this widget is focused. Returns `true` if `w` changed.
    fn on_char(&self, w: &mut Widget, draft: &mut String, ch: char) -> bool;
    /// Handles Enter / Backspace / Escape while focused. Returns `(config_changed, stay_focused)`.
    fn on_key(&self, w: &mut Widget, draft: &mut String, key: WidgetKey) -> (bool, bool);
}

static NOTE: note::StickyNote = note::StickyNote;
static TODO: todo::TodoList = todo::TodoList;

/// All registered Home widget implementations.
pub const REGISTRY: &[&dyn HomeWidget] = &[&NOTE, &TODO];

/// Looks up the implementation for a widget's `kind` key.
pub fn get(kind: &str) -> &'static dyn HomeWidget {
    REGISTRY.iter().copied().find(|w| w.kind() == kind).unwrap_or(&NOTE)
}

/// Extracts the widget id from a cluster block id (`"widget:<id>"`).
pub fn widget_id_of(block_id: &str) -> Option<&str> {
    block_id.strip_prefix("widget:")
}

/// Menu entries for adding any registered widget to `side`.
pub fn add_widget_entries(side: Side) -> Vec<Entry<Action>> {
    REGISTRY
        .iter()
        .map(|w| {
            item(
                w.label(),
                Action::Run(Command::AddWidget {
                    kind: w.kind().into(),
                    side,
                    title: w.default_title().into(),
                }),
            )
        })
        .collect()
}

/// Submenu offering "Add on left" and "Add on right" for all registered widget types.
pub fn add_widget_submenu() -> Vec<Entry<Action>> {
    vec![
        Entry::Sub("Add on left".into(), add_widget_entries(Side::Left)),
        Entry::Sub("Add on right".into(), add_widget_entries(Side::Right)),
    ]
}

/// Short preview snippet for distinguishing widgets in menus and search results.
pub fn widget_snippet(w: &Widget) -> Option<String> {
    if w.kind == "note" {
        w.text.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| {
            let mut s: String = l.chars().take(24).collect();
            if l.chars().count() > 24 {
                s.push('…');
            }
            s
        })
    } else if !w.items.is_empty() {
        Some(get(&w.kind).note(w))
    } else {
        None
    }
}

/// Human-readable menu label for an existing widget, e.g. `"Sticky Note (left) · Buy milk"`.
pub fn widget_summary(w: &Widget) -> String {
    let side = w.side.label();
    match widget_snippet(w) {
        Some(s) => format!("{} ({side}) · {s}", w.title),
        None => format!("{} ({side})", w.title),
    }
}

/// Submenu offering "Add on left", "Add on right", and (when widgets exist) "Delete widget".
pub fn manage_widget_submenu(cfg: &Config) -> Vec<Entry<Action>> {
    let mut rows = add_widget_submenu();
    if !cfg.widgets.is_empty() {
        let del = cfg
            .widgets
            .iter()
            .map(|w| item(widget_summary(w), Action::Widget(WidgetAct::Remove(w.id.as_str().into()))))
            .collect();
        rows.push(Entry::Line);
        rows.push(Entry::Sub("Delete widget".into(), del));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_exposes_note_and_todo_and_edits_cleanly() {
        assert_eq!(get("note").kind(), "note");
        assert_eq!(get("todo").kind(), "todo");
        assert_eq!(add_widget_entries(Side::Left).len(), REGISTRY.len());

        let mut cfg = Config::default();
        assert_eq!(manage_widget_submenu(&cfg).len(), 2);

        let nid = cfg.add_widget("note", Side::Left, "Sticky Note");
        let w = cfg.widget_mut(&nid).unwrap();
        let mut draft = String::new();
        assert!(get(&w.kind).on_char(w, &mut draft, 'H'));
        assert!(get(&w.kind).on_char(w, &mut draft, 'i'));
        assert_eq!(w.text, "Hi");
        assert_eq!(get(&w.kind).on_key(w, &mut draft, WidgetKey::Backspace), (true, true));
        assert_eq!(w.text, "H");

        let tid = cfg.add_widget("todo", Side::Right, "To-Do");
        let t = cfg.widget_mut(&tid).unwrap();
        let mut td = String::new();
        for ch in "Buy milk".chars() {
            assert!(!get(&t.kind).on_char(t, &mut td, ch));
        }
        assert_eq!(get(&t.kind).on_key(t, &mut td, WidgetKey::Enter), (true, true));
        assert_eq!(t.items.len(), 1);
        assert_eq!(t.items[0].text, "Buy milk");
        assert!(td.is_empty());

        let menu = manage_widget_submenu(&cfg);
        assert_eq!(menu.len(), 4);
        let Entry::Sub(label, del_rows) = &menu[3] else { panic!("expected Delete widget submenu") };
        assert_eq!(label, "Delete widget");
        assert_eq!(del_rows.len(), 2);
        assert!(matches!(
            &del_rows[0],
            Entry::Item(text, false, Action::Widget(WidgetAct::Remove(id))) if text == "Sticky Note (left) · H" && &**id == nid.as_str()
        ));
        assert!(matches!(
            &del_rows[1],
            Entry::Item(text, false, Action::Widget(WidgetAct::Remove(id))) if text == "To-Do (right) · 0 / 1 done" && &**id == tid.as_str()
        ));
    }
}
