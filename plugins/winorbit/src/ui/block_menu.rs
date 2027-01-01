//! Which blocks, and which sets of games, home shows: the rows for that in the menus.
use orbit_core::{Command, Config, Side};

use super::hud::Action;
use super::map::Map;
use super::power::power_entries;
use super::widgets::{self, WidgetAct};
use super::world::{Thing, GAMES, HUB, WINDOWS};
use crate::sys::menu::{item, Entry};

impl Map {
    /// Every block that can be taken away, ticked while it is there.
    pub fn block_rows(&self) -> Vec<Entry<Action>> {
        let row = |(id, title): &(std::sync::Arc<str>, String)| {
            let on = self.cfg.shows(id);
            Entry::Item(title.clone(), on, Action::Run(Command::ShowBlock { id: id.to_string(), on: !on }))
        };
        let mut rows: Vec<_> = self.world.optional.iter().map(row).collect();
        let sets = self.game_sets();
        if !sets.is_empty() {
            rows.extend([Entry::Line, Entry::Sub("Sets of games".into(), sets)]);
        }
        rows
    }

    /// The sets of games in Steam's own order.
    fn game_sets(&self) -> Vec<Entry<Action>> {
        let row = |title: &String| {
            let on = self.cfg.shows_games(title);
            Entry::Item(title.clone(), on, Action::Run(Command::GameSet { title: title.clone(), on: !on }))
        };
        let mut titles: Vec<&String> = vec![];
        for s in self.src.library.shelves.iter().filter(|s| !s.games.is_empty()) {
            if !titles.contains(&&s.title) {
                titles.push(&s.title);
            }
        }
        titles.into_iter().map(row).collect()
    }

    /// The right-click menu of a block. `on` is what the pointer is on inside it.
    pub fn block_entries(&self, id: &str, on: Option<&Thing>) -> Vec<Entry<Action>> {
        let mut m = vec![];
        if let Some(group) = super::pin_menu::pin_group_of(id) {
            m.extend(super::pin_menu::add_to_group_entries(self, group.clone()));
            if let Some(name) = group {
                m.push(item(format!("Delete group \"{name}\""), Action::DeleteGroup(name)));
            }
            m.push(Entry::Line);
        } else if let Some(wid) = widgets::widget_id_of(id) {
            if let Some(w) = self.cfg.widget(wid) {
                let other = if w.side == Side::Left { Side::Right } else { Side::Left };
                let label = format!("Move to the {} side", other.label());
                m.push(item(label, Action::Widget(WidgetAct::MoveSide(wid.into(), other))));
                m.push(item(format!("Delete {}", w.title), Action::Widget(WidgetAct::Remove(wid.into()))));
                m.push(Entry::Sub("Add widget".into(), widgets::add_widget_submenu()));
                m.push(Entry::Line);
            }
        }
        m.extend([item("Larger", Action::Scale(id.into(), 1.2)), item("Smaller", Action::Scale(id.into(), 1.0 / 1.2))]);
        if self.cfg.place_of(id, self.world.upright).is_some() {
            m.push(item("Reset size and position", Action::ResetBlock(id.into())));
        }
        if id == GAMES {
            m.push(Entry::Line);
            if let Some(title) = set_of(on) {
                m.push(item(format!("Hide {title}"), Action::Run(Command::GameSet { title: title.into(), on: false })));
            }
            m.push(Entry::Sub("Show".into(), self.game_sets()));
        }
        m.push(Entry::Line);
        if let Some(away) = removal(&self.cfg, id) {
            m.push(item("Remove from home", Action::Run(away)));
        }
        m.push(Entry::Sub("Blocks on home".into(), self.block_rows()));
        if widgets::widget_id_of(id).is_none() {
            m.push(Entry::Sub("Widgets (Notes, To-Do)".into(), widgets::manage_widget_submenu(&self.cfg)));
        }
        m.push(item("Reset all blocks", Action::Run(Command::ResetBlocks)));
        if id == HUB {
            m.push(Entry::Line);
            m.push(Entry::Sub("Power".into(), power_entries()));
        }
        m
    }
}

/// The set of games that is pointed at.
fn set_of(on: Option<&Thing>) -> Option<&str> {
    match on? {
        Thing::Shelf(id) => id.split_once(':').map(|s| s.1),
        _ => None,
    }
}

/// What takes a block away. The clock and the windows stay: Alt+Tab goes by them.
fn removal(cfg: &Config, id: &str) -> Option<Command> {
    if id == HUB || id == WINDOWS || widgets::widget_id_of(id).is_some() {
        return None;
    }
    let is = |side: Side, command: &str| id == format!("dock:{}:{command}", side.label());
    match cfg.docks.iter().find(|d| is(d.side, &d.command)) {
        Some(d) => Some(Command::Undock { command: d.command.clone() }),
        None => Some(Command::ShowBlock { id: id.into(), on: false }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbit_core::Dock;

    #[test]
    fn the_clock_and_the_windows_stay() {
        let dock = Dock { side: Side::Left, title: "Zen".into(), command: "zen.exe".into() };
        let cfg = Config { docks: vec![dock], ..Default::default() };
        assert_eq!((removal(&cfg, HUB), removal(&cfg, WINDOWS)), (None, None));
        assert_eq!(removal(&cfg, "dock:left:zen.exe"), Some(Command::Undock { command: "zen.exe".into() }));
        assert_eq!(removal(&cfg, "recent"), Some(Command::ShowBlock { id: "recent".into(), on: false }));
    }

    #[test]
    fn a_set_is_known_by_its_name() {
        assert_eq!(set_of(Some(&Thing::Shelf("2:Co-op: later".into()))), Some("Co-op: later"));
        assert_eq!(set_of(Some(&Thing::Cluster("games".into()))), None);
    }
}
