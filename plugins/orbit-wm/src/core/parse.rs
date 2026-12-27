//! Reads commands as i3 writes them.
use super::command::{Adjust, Command, Set, Where, Zoom};
use super::geom::{Axis, Dir};
use super::rules::Criteria;
use super::tree::{Amount, Reshape, Shape, Tabs};

/// A line of commands, separated by `;` or `,`.
pub fn parse_line(line: &str) -> Result<Vec<Command>, String> {
    let mut out = vec![];
    for part in pieces(line, ';') {
        // [...] counts up to the next semicolon
        if part.starts_with('[') {
            let (when, rest) = Criteria::parse(&part)?;
            let run = pieces(rest, ',').iter().map(|p| on(p)).collect::<Result<Vec<_>, _>>()?;
            out.push(Command::On(when, run));
        } else {
            for p in pieces(&part, ',') {
                out.push(parse(&p)?);
            }
        }
    }
    Ok(out)
}

/// A command that can be for certain windows.
fn on(s: &str) -> Result<Command, String> {
    use Command::*;
    match if s == "focus" { FocusIt } else { parse(s)? } {
        c @ (FocusIt | Kill | Floating(_) | Fullscreen(_) | MoveTo(_) | Stash | Scratchpad) => Ok(c),
        c @ (Mark { .. } | Unmark(_) | MoveToMark(_) | SwapWithMark(_)) => Ok(c),
        _ => Err(format!("not possible behind [ ]: {s}")),
    }
}

/// Whether the quote at `i` is meant as one, `\\"`. If none comes after it, it ends a path such as "C:\\Games\\".
fn literal(line: &str, i: usize) -> bool {
    line[..i].ends_with('\\') && line[i + 1..].contains('"')
}

fn pieces(line: &str, at: char) -> Vec<String> {
    let (mut out, mut quoted) = (vec![String::new()], false);
    for (i, c) in line.char_indices() {
        if c == '"' && !(quoted && literal(line, i)) {
            quoted = !quoted;
        } else if !quoted && c == at {
            out.push(String::new());
            continue;
        }
        if let Some(p) = out.last_mut() {
            p.push(c);
        }
    }
    out.iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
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
            Some(d) => Command::Move(d, words.get(1).map_or(Some(10), |n| n.trim_end_matches("px").parse::<i32>().ok().map(|v| v.clamp(-10_000, 10_000)))?),
            None if words.iter().filter(|w| !matches!(**w, "container" | "window" | "to")).eq(&["scratchpad"]) => Command::Stash,
            None if after_mark(rest, "move").is_some() => Command::MoveToMark(after_mark(rest, "move")?),
            None => {
                let to = ["container to workspace ", "window to workspace ", "to workspace ", "workspace "];
                Command::MoveTo(place(to.iter().find_map(|p| rest.strip_prefix(p))?)?)
            }
        },
        "swap" => Command::SwapWithMark(after_mark(rest, "swap")?),
        "mark" => {
            let mut flags = vec![];
            let mut tail = rest;
            while tail.starts_with("--") {
                let (flag, next) = tail.split_once(char::is_whitespace).unwrap_or((tail, ""));
                if !matches!(flag, "--add" | "--replace" | "--toggle") {
                    return None;
                }
                flags.push(flag);
                tail = next.trim_start();
            }
            let name = unquote(tail);
            if name.is_empty() {
                return None;
            }
            Command::Mark { name: name.to_string(), add: flags.contains(&"--add"), toggle: flags.contains(&"--toggle") }
        }
        "unmark" => Command::Unmark(Some(unquote(rest).to_string()).filter(|n| !n.is_empty())),
        "scratchpad" => (rest == "show").then_some(Command::Scratchpad)?,
        "games" => (rest == "show").then_some(Command::Games)?,
        "menu" => rest.is_empty().then_some(Command::Menu)?,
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
            let end = line.starts_with('"').then(|| line.match_indices('"').skip(1).find(|q| !literal(line, q.0))).flatten();
            let line = if end.is_some_and(|e| e.0 + 1 == line.len()) { unquote(line).replace("\\\"", "\"") } else { line.into() };
            (!line.is_empty()).then_some(Command::Exec(line))?
        }
        "reload" | "restart" => Command::Reload,
        "exit" => Command::Exit,
        "tiling" => Command::Tiling(set(arg)?),
        "nop" => Command::Nop,
        _ => return None,
    })
}

/// The name in `move window to mark x` and `swap container with mark x`, without the first word.
fn after_mark(rest: &str, verb: &str) -> Option<String> {
    let rest = rest.strip_prefix("container ").or(rest.strip_prefix("window ")).unwrap_or(rest);
    let rest = rest.strip_prefix(if verb == "swap" { "with " } else { "to " })?;
    Some(unquote(rest.strip_prefix("mark ")?).to_string()).filter(|n| !n.is_empty())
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
    let number = |i: usize| words.get(i).map_or(Some(10), |n| n.parse::<i32>().ok().map(|v| v.clamp(-10_000, 10_000)));
    let px = number(2)?.saturating_mul(sign);
    let by = match words.get(3) {
        Some(&"ppt") => Amount::Percent(px),
        _ if words.get(4) == Some(&"or") => Amount::Percent(number(5)?.saturating_mul(sign)),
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
    Some(Command::Gaps { outer, how, px: words.get(1)?.trim_end_matches("px").parse::<i32>().ok()?.clamp(-200, 200) })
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
            ("mark --add --toggle \"a b\"", Command::Mark { name: "a b".into(), add: true, toggle: true }),
            ("unmark", Command::Unmark(None)),
            ("move window to mark x", Command::MoveToMark("x".into())),
            ("swap container with mark x", Command::SwapWithMark("x".into())),
            ("split v", Command::Split(Some(Axis::Down))),
            ("layout toggle split", Command::Layout(Reshape::Turn)),
            ("layout stacking", Command::Layout(Reshape::To(Shape::Tabs(Tabs::Stacked)))),
            ("layout toggle tabbed split", Command::Layout(Reshape::Next(vec![Shape::Tabs(Tabs::Tabbed), Shape::Split(None)]))),
            ("fullscreen toggle", Command::Fullscreen(Set::Toggle)),
            ("mode \"resize\"", Command::Mode("resize".into())),
            ("exec --no-startup-id wt.exe -d .", Command::Exec("wt.exe -d .".into())),
            ("exec \"C:\\a b\\x.exe\" -y", Command::Exec("\"C:\\a b\\x.exe\" -y".into())),
            ("zoom in", Command::Zoom(Zoom::In)),
            ("games show", Command::Games),
            ("menu", Command::Menu),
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
        // what is in [ ] counts up to the semicolon
        let v = parse_line("[con_mark=\"a, b;\"] move scratchpad, focus; kill").unwrap();
        assert!(matches!(&v[..], [Command::On(w, run), Command::Kill] if w.mark.as_deref() == Some("a, b;") && run[..] == [Command::Stash, Command::FocusIt]));
        assert!(parse_line("[class=\"x\"] split v").is_err());
        assert!(parse_line("kill; dance").unwrap_err().contains("dance"));
        assert!(parse("layout toggle round").is_err() && parse("focus").is_err() && parse("workspace __x").is_err());
        // mark name colliding with flag text, escaped quotes inside exec, and extreme numbers
        assert_eq!(parse("mark --add add"), Ok(Command::Mark { name: "add".into(), add: true, toggle: false }));
        assert!(parse("mark --add \"\"").is_err());
        let exec = |line: &str| match &parse_line(line).unwrap()[..] {
            [Command::Exec(l), rest @ ..] => (l.clone(), rest.len()),
            other => panic!("{other:?}"),
        };
        assert_eq!(exec(r#"exec "cmd /c echo \"hi\"; exit""#), (r#"cmd /c echo "hi"; exit"#.into(), 0));
        assert_eq!(exec(r#"exec "cmd /c echo \"hi\" you""#), (r#"cmd /c echo "hi" you"#.into(), 0));
        assert_eq!(exec(r#"exec "D:\My Games\"; kill"#), (r"D:\My Games\".into(), 1));
        assert_eq!(exec(r#"exec "C:\a b\x.exe" -d "C:\c d""#), (r#""C:\a b\x.exe" -d "C:\c d""#.into(), 0));
        assert!(parse("resize shrink width -2147483648").is_ok());
        assert!(parse("gaps inner plus 2147483647").is_ok());
    }
}
