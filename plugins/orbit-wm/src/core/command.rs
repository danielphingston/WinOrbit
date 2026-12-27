//! i3's commands, as they stand after a shortcut in the config file or on the command line.
use super::geom::{Axis, Dir};
use super::tree::{Amount, Reshape, Shape, Tabs};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Set {
    On,
    Off,
    Toggle,
}

impl Set {
    pub fn of(self, now: bool) -> bool {
        match self {
            Set::On => true,
            Set::Off => false,
            Set::Toggle => !now,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    Name(String),
    Next,
    Prev,
    /// The workspace shown before this one.
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Adjust {
    Set,
    Plus,
    Minus,
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zoom {
    In,
    Out,
    Off,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Focus(Dir),
    FocusParent,
    FocusChild,
    /// Between the tiles and the floating windows.
    FocusMode,
    /// In pixels for a floating window; a tile goes one place further.
    Move(Dir, i32),
    MoveTo(Where),
    /// Onto the scratchpad.
    Stash,
    /// Shows a window of the scratchpad, or hides it.
    Scratchpad,
    Go(Where),
    Split(Option<Axis>),
    Layout(Reshape),
    Floating(Set),
    Fullscreen(Set),
    /// `either`: that side, or the opposite one if nothing lies there (`width` and `height`).
    Resize { dir: Dir, either: bool, px: i32, by: Amount },
    Gaps { outer: bool, how: Adjust, px: i32 },
    /// Not in i3: the split around the window fills the screen, then a smaller one, then the window alone.
    Zoom(Zoom),
    /// Not in i3: whether tiles keep the title bar that Windows gives them.
    Titles(Set),
    Mode(String),
    Kill,
    Exec(String),
    Reload,
    Exit,
    /// Not in i3: gives all windows back, and takes them again.
    Tiling(Set),
    Nop,
}

/// A line of commands, separated by `;` or `,`.
pub fn parse_line(line: &str) -> Result<Vec<Command>, String> {
    pieces(line).into_iter().filter(|p| !p.is_empty()).map(|p| parse(&p)).collect()
}

fn pieces(line: &str) -> Vec<String> {
    let (mut out, mut quoted) = (vec![String::new()], false);
    for c in line.chars() {
        quoted ^= c == '"';
        if !quoted && (c == ';' || c == ',') {
            out.push(String::new());
        } else if let Some(p) = out.last_mut() {
            p.push(c);
        }
    }
    out.iter().map(|p| p.trim().to_string()).collect()
}

fn dir(s: &str) -> Option<Dir> {
    Some(match s {
        "left" => Dir::Left,
        "right" => Dir::Right,
        "up" => Dir::Up,
        "down" => Dir::Down,
        _ => return None,
    })
}

fn shape(s: &str) -> Option<Shape> {
    Some(match s {
        "splith" => Shape::Split(Some(Axis::Across)),
        "splitv" => Shape::Split(Some(Axis::Down)),
        "split" | "default" => Shape::Split(None),
        "tabbed" => Shape::Tabs(Tabs::Tabbed),
        "stacking" | "stacked" => Shape::Tabs(Tabs::Stacked),
        _ => return None,
    })
}

/// `show`, `hide` or `toggle`
pub fn titles(s: &str) -> Option<Set> {
    Some(match s {
        "show" => Set::On,
        "hide" => Set::Off,
        "toggle" => Set::Toggle,
        _ => return None,
    })
}

fn set(s: Option<&str>) -> Option<Set> {
    Some(match s {
        None | Some("toggle") => Set::Toggle,
        Some("enable" | "on") => Set::On,
        Some("disable" | "off") => Set::Off,
        _ => return None,
    })
}

pub fn unquote(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s)
}

fn place(rest: &str) -> Option<Where> {
    let rest = rest.strip_prefix("number ").unwrap_or(rest);
    let rest = rest.strip_prefix("--no-auto-back-and-forth ").unwrap_or(rest);
    Some(match unquote(rest) {
        "" => return None,
        inner if inner.starts_with("__") => return None, // i3 keeps these to itself, as the scratchpad
        "next" | "next_on_output" => Where::Next,
        "prev" | "prev_on_output" => Where::Prev,
        "back_and_forth" => Where::Back,
        name => Where::Name(name.to_string()),
    })
}

pub fn parse(s: &str) -> Result<Command, String> {
    one(s.trim()).ok_or_else(|| format!("not understood: {}", s.trim()))
}

fn one(s: &str) -> Option<Command> {
    let (verb, rest) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
    let rest = rest.trim();
    let words: Vec<&str> = rest.split_whitespace().collect();
    let arg = words.first().copied();
    Some(match verb {
        "focus" => match arg? {
            "parent" => Command::FocusParent,
            "child" => Command::FocusChild,
            "mode_toggle" => Command::FocusMode,
            d => Command::Focus(dir(d)?),
        },
        "move" => match dir(arg?) {
            Some(d) => Command::Move(d, words.get(1).map_or(Some(10), |n| n.trim_end_matches("px").parse().ok())?),
            None if words.iter().filter(|w| !matches!(**w, "container" | "window" | "to")).eq(&["scratchpad"]) => Command::Stash,
            None => {
                let to = ["container to workspace ", "window to workspace ", "to workspace ", "workspace "];
                Command::MoveTo(place(to.iter().find_map(|p| rest.strip_prefix(p))?)?)
            }
        },
        "scratchpad" => (rest == "show").then_some(Command::Scratchpad)?,
        "workspace" => Command::Go(place(rest)?),
        "split" => Command::Split(match arg? {
            "h" | "horizontal" => Some(Axis::Across),
            "v" | "vertical" => Some(Axis::Down),
            "t" | "toggle" => None,
            _ => return None,
        }),
        "layout" => Command::Layout(match (arg?, &words[1..]) {
            ("toggle", []) => Reshape::Next(["stacking", "tabbed", "split"].into_iter().filter_map(shape).collect()),
            ("toggle", ["split"]) => Reshape::Turn,
            ("toggle", ["all"]) => Reshape::Next(["stacking", "tabbed", "splith", "splitv"].into_iter().filter_map(shape).collect()),
            ("toggle", some) => Reshape::Next(some.iter().map(|s| shape(s)).collect::<Option<_>>()?),
            (one, []) => Reshape::To(shape(one)?),
            _ => return None,
        }),
        "floating" => Command::Floating(set(arg)?),
        "fullscreen" => Command::Fullscreen(set(arg)?),
        "resize" => resize(&words)?,
        "gaps" => gaps(&words)?,
        "zoom" => Command::Zoom(match arg? {
            "in" => Zoom::In,
            "out" => Zoom::Out,
            "off" => Zoom::Off,
            _ => return None,
        }),
        "title_bars" => Command::Titles(titles(arg?)?),
        "mode" => Command::Mode(unquote(rest).to_string()),
        "kill" => Command::Kill,
        "exec" => {
            let line = rest.strip_prefix("--no-startup-id").unwrap_or(rest).trim();
            // quoted as a whole, to protect commas: not when only the program's path is in quotes
            let whole = line.len() > 1 && line.starts_with('"') && line.find("\" ").is_none();
            let line = if whole { unquote(line) } else { line };
            (!line.is_empty()).then(|| Command::Exec(line.to_string()))?
        }
        "reload" | "restart" => Command::Reload,
        "exit" => Command::Exit,
        "tiling" => Command::Tiling(set(arg)?),
        "nop" => Command::Nop,
        _ => return None,
    })
}

/// `grow width 10 px or 5 ppt`
fn resize(words: &[&str]) -> Option<Command> {
    let sign = match *words.first()? {
        "grow" => 1,
        "shrink" => -1,
        _ => return None,
    };
    let (dir, either) = match *words.get(1)? {
        "width" => (Dir::Right, true),
        "height" => (Dir::Down, true),
        d => (dir(d)?, false),
    };
    let number = |i: usize| words.get(i).map_or(Some(10), |n| n.parse::<i32>().ok());
    let px = number(2)? * sign;
    let by = match words.get(3) {
        Some(&"ppt") => Amount::Percent(px),
        _ if words.get(4) == Some(&"or") => Amount::Percent(number(5)? * sign),
        _ => Amount::Pixels(px),
    };
    Some(Command::Resize { dir, either, px, by })
}

/// `inner all plus 5`; which workspaces is ignored, as the gaps are the same everywhere.
fn gaps(words: &[&str]) -> Option<Command> {
    let outer = match *words.first()? {
        "inner" => false,
        "outer" => true,
        _ => return None,
    };
    let words = if matches!(words.get(1), Some(&("all" | "current"))) { &words[2..] } else { &words[1..] };
    let how = match *words.first()? {
        "set" => Adjust::Set,
        "plus" => Adjust::Plus,
        "minus" => Adjust::Minus,
        "toggle" => Adjust::Toggle,
        _ => return None,
    };
    Some(Command::Gaps { outer, how, px: words.get(1)?.trim_end_matches("px").parse().ok()? })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i3s_own_lines_are_understood() {
        let name = |s: &str| Where::Name(s.into());
        for (line, want) in [
            ("focus left", Command::Focus(Dir::Left)),
            ("move container to workspace number 3", Command::MoveTo(name("3"))),
            ("move left 20 px", Command::Move(Dir::Left, 20)),
            ("workspace \"2: web\"", Command::Go(name("2: web"))),
            ("workspace back_and_forth", Command::Go(Where::Back)),
            ("move container to scratchpad", Command::Stash),
            ("move scratchpad", Command::Stash),
            ("scratchpad show", Command::Scratchpad),
            ("split v", Command::Split(Some(Axis::Down))),
            ("layout toggle split", Command::Layout(Reshape::Turn)),
            ("layout stacking", Command::Layout(Reshape::To(Shape::Tabs(Tabs::Stacked)))),
            ("layout toggle tabbed split", Command::Layout(Reshape::Next(vec![Shape::Tabs(Tabs::Tabbed), Shape::Split(None)]))),
            ("fullscreen toggle", Command::Fullscreen(Set::Toggle)),
            ("mode \"resize\"", Command::Mode("resize".into())),
            ("exec --no-startup-id wt.exe -d .", Command::Exec("wt.exe -d .".into())),
            ("exec \"C:\\a b\\x.exe\" -y", Command::Exec("\"C:\\a b\\x.exe\" -y".into())),
            ("zoom in", Command::Zoom(Zoom::In)),
            ("title_bars toggle", Command::Titles(Set::Toggle)),
            ("gaps inner all plus 5", Command::Gaps { outer: false, how: Adjust::Plus, px: 5 }),
        ] {
            assert_eq!(parse(line).as_ref(), Ok(&want), "{line}");
        }
        let shrink = Command::Resize { dir: Dir::Right, either: true, px: -10, by: Amount::Percent(-5) };
        assert_eq!(parse("resize shrink width 10 px or 5 ppt"), Ok(shrink));
    }

    #[test]
    fn one_line_can_hold_several() {
        let v = parse_line("move container to workspace 2; workspace 2").unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(parse_line("exec \"a, b; c\"").unwrap(), [Command::Exec("a, b; c".into())]);
        assert!(parse_line("kill; dance").unwrap_err().contains("dance"));
        assert!(parse("layout toggle round").is_err() && parse("focus").is_err() && parse("workspace __x").is_err());
    }
}
