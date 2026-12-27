//! i3's config file. What is not understood is reported and skipped, so that one typo does not leave you without shortcuts.
use super::command::{Command, Set, Split, Where, parse_line, titles, unquote};
use super::keys;
use super::model::Remember;
pub use super::look::{Look, Tone};
use super::rules::{Criteria, Rule};

/// The file a first start writes.
pub const DEFAULT: &str = include_str!("../../orbitwm.conf");

#[derive(Debug, Clone, PartialEq)]
pub struct Bind {
    /// "default", or the one between the braces of `mode "..." { }`.
    pub mode: String,
    pub mods: u8,
    pub vk: u16,
    pub run: Vec<Command>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    pub line: String,
    /// Also after a reload: `exec_always`.
    pub always: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Config {
    pub binds: Vec<Bind>,
    pub look: Look,
    pub rules: Vec<Rule>,
    pub start: Vec<Start>,
    pub back_and_forth: bool,
    /// Where a program opens that has no window yet. None: on the workspace in use.
    pub home: Option<String>,
    pub remember: Remember,
    /// Goes along with a window that opens on another workspace.
    pub follow: bool,
    pub split: Split,
    /// Line number and what is wrong with it.
    pub problems: Vec<(usize, String)>,
}

pub const MAIN_MODE: &str = "default";

/// Fine in i3, without a meaning here.
const IGNORED: [&str; 8] = [
    "font", "floating_modifier", "popup_during_fullscreen", "title_align", "client.urgent",
    "client.placeholder", "client.background", "focus_on_window_activation",
];

const MAX_CONFIG_BYTES: usize = 256 * 1024;
const MAX_LINE_BYTES: usize = 8 * 1024;
const MAX_VARS: usize = 256;

impl Config {
    pub fn parse(text: &str) -> Self {
        let mut c = Self::default();
        if text.len() > MAX_CONFIG_BYTES {
            c.problems.push((1, "config file is too large".into()));
            return c;
        }
        let mut vars: Vec<(String, String)> = vec![];
        let mut mode = MAIN_MODE.to_string();
        let mut skipping = 0; // braces deep in a block that is not for us
        for (n, line) in joined(text) {
            if skipping > 0 {
                skipping += line.matches('{').count() as i32 - line.matches('}').count() as i32;
                continue;
            }
            if let Some(rest) = line.strip_prefix("set ") {
                match rest.trim().split_once(char::is_whitespace) {
                    Some((name, value)) if name.starts_with('$') => {
                        let Some(value) = fill(value.trim(), &vars) else {
                            c.problems.push((n, "expanded value is too long".into()));
                            continue;
                        };
                        vars.retain(|v| v.0 != name);
                        if vars.len() >= MAX_VARS {
                            c.problems.push((n, "too many variables".into()));
                            continue;
                        }
                        vars.push((name.to_string(), value));
                        // $mod must not be found in $modifier
                        vars.sort_by_key(|v| std::cmp::Reverse(v.0.len()));
                    }
                    _ => c.problems.push((n, "set needs a $name and a value".into())),
                }
                continue;
            }
            let Some(line) = fill(&line, &vars) else {
                c.problems.push((n, "expanded line is too long".into()));
                continue;
            };
            if line == "}" {
                mode = MAIN_MODE.into();
            } else if let Some(name) = line.strip_prefix("mode ").and_then(|l| l.strip_suffix('{')) {
                mode = unquote(name).to_string();
            } else if line.ends_with('{') {
                c.problems.push((n, format!("no such block here: {}", line.trim_end_matches('{').trim())));
                skipping = 1;
            } else if let Err(e) = c.line(&line, &mode) {
                c.problems.push((n, e));
            }
        }
        c
    }

    fn line(&mut self, line: &str, mode: &str) -> Result<(), String> {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let look = &mut self.look;
        match word {
            "bindsym" => return self.bind(rest, mode),
            "gaps" => {
                let (which, v) = rest.split_once(char::is_whitespace).ok_or("gaps needs inner or outer and a number")?;
                match which {
                    "inner" => look.inner = pixels(v)?,
                    "outer" => look.outer = pixels(v)?,
                    _ => return Err(format!("only inner and outer gaps, not \"{which}\"")),
                }
            }
            "smart_gaps" => look.smart_gaps = yes(rest)?,
            "smart_borders" => look.smart_borders = yes(rest)?,
            "hide_edge_borders" => look.smart_borders = matches!(rest, "smart" | "smart_no_gaps"),
            "default_border" | "new_window" => look.border = border(rest)?,
            "default_floating_border" | "new_float" => look.floating_border = border(rest)?,
            // i3's order: title border, background, text, indicator, border of the window. The last one is what ours is
            "client.focused" => (look.focused, look.titles_of[Tone::Focused as usize]) = colours(rest)?,
            "client.focused_inactive" => look.titles_of[Tone::Front as usize] = colours(rest)?.1,
            "client.unfocused" => (look.unfocused, look.titles_of[Tone::Behind as usize]) = colours(rest)?,
            "corners" => {
                look.round = match rest {
                    "round" => Some(true),
                    "square" => Some(false),
                    "default" => None,
                    _ => return Err("corners are round, square or default".into()),
                }
            }
            "title_bars" => {
                look.titles = match titles(rest) {
                    Some(Set::On) => true,
                    Some(Set::Off) => false,
                    _ => return Err("title_bars is show or hide".into()),
                }
            }
            "auto_split" => self.split = if rest == "golden" { Split::Golden } else if yes(rest)? { Split::Half } else { Split::No },
            "zoom_animation" => look.zoom_ms = if rest == "no" { 0 } else { rest.trim_end_matches("ms").trim_end().parse().ok().filter(|n| (0..=2000).contains(n)).ok_or("zoom_animation is a number of milliseconds, or no")? },
            "show_marks" => look.marks = yes(rest)?,
            "dock_workspaces" => look.dock = Look::read_dock(rest)?,
            "default_workspace" => self.home = if rest == "current" { None } else { Some(workspace(rest)?) },
            "remember_workspace" if rest.starts_with('[') => self.remember.too(rest)?,
            "remember_workspace" => self.remember = if yes(rest)? { Remember::All } else { Remember::No },
            "follow_new_windows" => self.follow = yes(rest)?,
            "workspace_auto_back_and_forth" => self.back_and_forth = yes(rest)?,
            "for_window" => {
                let (when, run) = Criteria::parse(rest)?;
                if when.mark.is_some() {
                    return Err("a window that opens has no mark yet".into());
                }
                let run = parse_line(run)?;
                let able = |c: &Command| matches!(c, Command::Floating(_) | Command::Fullscreen(_) | Command::MoveTo(_) | Command::Stash | Command::Mark { .. });
                if !run.iter().all(able) {
                    return Err("a rule can only float, mark, make fullscreen, or move to a workspace or the scratchpad".into());
                }
                self.rules.push(Rule { when, run });
            }
            "assign" => {
                let (when, to) = Criteria::parse(rest)?;
                self.rules.push(Rule { when, run: vec![Command::MoveTo(Where::Name(workspace(to)?))] });
            }
            "exec" | "exec_always" => match &parse_line(&format!("exec {rest}"))?[..] {
                [Command::Exec(line)] => self.start.push(Start { line: line.clone(), always: word == "exec_always" }),
                _ => return Err("one program per line".into()),
            },
            w if IGNORED.contains(&w) => {}
            _ => return Err(format!("not supported: {word}")),
        }
        Ok(())
    }

    fn bind(&mut self, rest: &str, mode: &str) -> Result<(), String> {
        let (combo, line) = rest.split_once(char::is_whitespace).ok_or("bindsym needs a key and a command")?;
        if combo.starts_with("--") {
            return Err(format!("{combo} is not supported"));
        }
        let (mods, vk) = keys::parse(combo)?;
        if (mods, vk) == (keys::WIN, b'L' as u16) {
            return Err("Win+L always locks the PC, Windows allows no other use".into());
        }
        if mods == 0 && mode == MAIN_MODE && !(0x70..=0x87).contains(&vk) {
            return Err(format!("{combo} alone would no longer reach any program"));
        }
        if mods == 0 && keys::wheel(vk) {
            return Err(format!("{combo} needs a key to hold"));
        }
        let run = parse_line(line)?;
        let same = |b: &Bind| b.mode == mode && b.mods == mods && b.vk == vk;
        let twice = self.binds.iter().any(same);
        self.binds.retain(|b| !same(b));
        self.binds.push(Bind { mode: mode.to_string(), mods, vk, run });
        if twice { Err(format!("{combo} is set twice, the last one counts")) } else { Ok(()) }
    }
}

/// The lines that say something, with those that end in `\` joined to the next.
fn joined(text: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = vec![];
    let mut open = false;
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if !open && line.starts_with('#') {
            continue;
        }
        let (part, more) = line.strip_suffix(" \\").map_or((line, false), |l| (l.trim_end(), true));
        match out.last_mut().filter(|_| open) {
            Some(last) => last.1 += &format!(" {part}"),
            None => out.push((i + 1, part.to_string())),
        }
        open = more;
    }
    out.retain(|l| !l.1.is_empty());
    out
}

/// Single-pass `$var` expansion with a hard length cap (prevents exponential "billion laughs" expansion).
fn fill(line: &str, vars: &[(String, String)]) -> Option<String> {
    if vars.is_empty() || !line.contains('$') {
        return (line.len() <= MAX_LINE_BYTES).then(|| line.to_string());
    }
    let mut out = String::with_capacity(line.len().min(MAX_LINE_BYTES));
    let mut rest = line;
    while !rest.is_empty() {
        let Some(pos) = rest.find('$') else {
            if out.len() + rest.len() > MAX_LINE_BYTES { return None; }
            out.push_str(rest);
            break;
        };
        if out.len() + pos > MAX_LINE_BYTES { return None; }
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        if let Some((name, val)) = vars.iter().find(|(n, _)| rest.starts_with(n.as_str())) {
            if out.len() + val.len() > MAX_LINE_BYTES { return None; }
            out.push_str(val);
            rest = &rest[name.len()..];
        } else {
            if out.len() + 1 > MAX_LINE_BYTES { return None; }
            out.push('$');
            rest = &rest[1..];
        }
    }
    Some(out)
}

/// `2`, `number 2`, `workspace number 2` or a name.
fn workspace(s: &str) -> Result<String, String> {
    let name = unquote(s.trim_start_matches(['→', ' ']).trim_start_matches("workspace ").trim_start_matches("number ").trim());
    if name.is_empty() || name.starts_with("__") {
        return Err("this needs a workspace, as 2".into());
    }
    Ok(name.to_string())
}

fn pixels(s: &str) -> Result<i32, String> {
    let n = s.trim().trim_end_matches("px").trim().parse::<i32>();
    n.ok().filter(|n| (0..=200).contains(n)).ok_or_else(|| format!("not a length from 0 to 200: {s}"))
}

fn border(s: &str) -> Result<i32, String> {
    match s.split_once(char::is_whitespace).unwrap_or((s, "2")) {
        ("none", _) => Ok(0),
        ("pixel" | "normal", n) => pixels(n),
        _ => Err("a border is none or pixel <width>".into()),
    }
}

fn yes(s: &str) -> Result<bool, String> {
    match s {
        "on" | "yes" | "true" | "1" => Ok(true),
        "off" | "no" | "false" | "0" => Ok(false),
        _ => Err(format!("on or off, not \"{s}\"")),
    }
}

/// That of the border, and background and text of the title if there is more than one.
fn colours(s: &str) -> Result<(u32, Option<(u32, u32)>), String> {
    let one = |c: &str| {
        let hex = c.strip_prefix('#').filter(|h| h.len() == 6);
        hex.and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or_else(|| format!("not a colour like #4c7899: {c}"))
    };
    let all: Vec<u32> = s.split_whitespace().map(one).collect::<Result<_, _>>()?;
    let border = all.get(4).or(all.first()).ok_or("a colour is missing")?;
    Ok((*border, all.get(1).copied().zip(all.get(2).copied())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::Dir;

    #[test]
    fn the_file_we_write_has_no_mistakes() {
        let c = Config::parse(DEFAULT);
        assert_eq!(c.problems, []);
        let run = |mods, vk: u8| c.binds.iter().find(|b| b.mode == MAIN_MODE && b.mods == mods && b.vk == vk as u16).map(|b| &b.run[..]);
        for (i, k) in (b'1'..=b'9').enumerate() {
            let to = Where::Name((i + 1).to_string());
            assert_eq!(run(keys::WIN, k), Some(&[Command::Go(to.clone())][..]));
            assert_eq!(run(keys::WIN | keys::SHIFT, k), Some(&[Command::MoveTo(to)][..]));
        }
        assert_eq!(run(keys::WIN, 0x25), Some(&[Command::Focus(Dir::Left)][..]));
        assert!(c.binds.iter().any(|b| b.mode == "resize" && b.vk == 0x1B), "a way out of the resize mode");
        // these stay with Windows and WinOrbit
        for &k in b"ERVDISL\t " {
            assert_eq!(run(keys::WIN, k), None, "{}", k as char);
        }
    }

    #[test]
    fn mistakes_are_reported_and_the_rest_still_works() {
        let c = Config::parse("bindsym Mod4+x dance\nbar {\n  colors {\n  }\n}\nfoo 1\ngaps inner 7\nbindsym Mod4+l kill\nbindsym x kill");
        assert_eq!(c.problems.iter().map(|p| p.0).collect::<Vec<_>>(), [1, 2, 6, 8, 9]);
        assert_eq!((c.look.inner, c.binds.len()), (7, 0));
    }

    #[test]
    fn variables_modes_and_long_lines() {
        let c = Config::parse(
            "set $mod Mod1\nset $modes \"a b\"\nmode $modes {\n bindsym Escape mode \"default\"\n}\nbindsym $mod+a \\\n  split v; \\\n  kill\n",
        );
        assert_eq!(c.problems, []);
        assert_eq!((c.binds[0].mode.as_str(), c.binds[0].vk), ("a b", 0x1B));
        assert_eq!((c.binds[1].mods, c.binds[1].run.len()), (keys::ALT, 2));
    }

    #[test]
    fn looks_are_read_as_i3_writes_them() {
        let c = Config::parse("client.focused #000001 #000002 #000003 #000004 #abcdef\nclient.unfocused #123456\ndefault_border none\ncorners square\ntitle_bars hide");
        assert_eq!((c.look.focused, c.look.unfocused, c.look.border, c.look.round), (0xabcdef, 0x123456, 0, Some(false)));
        assert_eq!((c.look.title(Tone::Focused), c.look.title(Tone::Behind)), ((2, 3), (0x123456, 0xFFFFFF)));
        assert!(!c.look.titles && Look::default().titles);
        assert_eq!(Config::parse("client.focused red").problems.len(), 1);
    }

    #[test]
    fn the_workspace_for_new_programs() {
        let read = |s: &str| (Config::parse(s).home, Config::parse(s).problems.len());
        for s in ["default_workspace 5", "default_workspace number 5", "default_workspace workspace \"5\""] {
            assert_eq!(read(s), (Some("5".into()), 0), "{s}");
        }
        assert_eq!((read("default_workspace 5\ndefault_workspace current"), read("default_workspace")), ((None, 0), (None, 1)));
        assert!(Config::parse("follow_new_windows yes").follow && !Config::parse(DEFAULT).follow && Config::parse(DEFAULT).home.is_none());
        let kept = |s: &str| (Config::parse(s).remember, Config::parse(s).problems.len());
        assert_eq!((kept("remember_workspace yes"), kept(DEFAULT)), ((Remember::All, 0), (Remember::No, 0)));
        assert!(matches!(kept("remember_workspace [exe=\"a\"]\nremember_workspace [exe=\"b\"]"), (Remember::These(all), 0) if all.len() == 2));
        assert_eq!(kept("remember_workspace [exe=\"a\"] 5"), (Remember::No, 1));
        assert_eq!(Config::parse("assign [exe=\"x\"]").problems.len(), 1);
    }

    #[test]
    fn variable_expansion_is_bounded() {
        let mut bomb = String::from("set $a 0123456789\n");
        for _ in 0..16 {
            bomb.push_str("set $a $a$a$a$a$a$a$a$a$a$a\n");
        }
        let c = Config::parse(&bomb);
        assert!(!c.problems.is_empty());
    }
}
