//! Settings that are made for some programs and not for others, and the file with those made in the window menu.
use super::config::yes;
use super::rules::{About, Criteria};

/// Yes or no, for all programs or for certain ones. What is said last counts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Choices(Vec<(Option<Criteria>, bool)>);

impl Choices {
    /// `yes`, `no`, `[exe="..."]` or `[exe="..."] no`
    pub fn read(&mut self, s: &str) -> Result<(), String> {
        if !s.starts_with('[') {
            self.0 = vec![(None, yes(s)?)];
            return Ok(());
        }
        let (when, answer) = Criteria::parse(s)?;
        if when.mark.is_some() {
            return Err("a window that opens has no mark yet".into());
        }
        self.0.push((Some(when), answer.is_empty() || yes(answer)?));
        Ok(())
    }

    pub fn of(&self, w: &About) -> bool {
        self.0.iter().rev().find(|c| c.0.as_ref().is_none_or(|when| when.fits(w, &[]))).is_some_and(|c| c.1)
    }

    /// False if it is no for all of them.
    pub fn any(&self) -> bool {
        self.0.iter().any(|c| c.1)
    }
}

/// Where a program opens.
#[derive(Debug, Clone, PartialEq)]
pub enum Home {
    /// Where it was last.
    Last,
    /// On the workspace in use, or the default one.
    Here,
    At(String),
}

const HEAD: &str = "# What was chosen in the window menu of orbit-wm. It is read after orbitwm.conf, and counts for more.\n";

/// The text of the file, with this line for the program instead of the one it had.
fn with(text: &str, exe: &str, word: &str, value: Option<&str>) -> String {
    let key = format!("{word} [exe=\"^{}$\"]", exe.to_lowercase());
    let others = text.lines().filter(|l| !l.starts_with(&key) && !l.starts_with('#') && !l.trim().is_empty());
    let mut out: String = std::iter::once(HEAD.trim_end()).chain(others).map(|l| format!("{l}\n")).collect();
    if let Some(v) = value {
        out += &format!("{key} {v}\n");
    }
    out
}

pub fn with_home(text: &str, exe: &str, home: &Home) -> String {
    let (at, last) = match home {
        Home::Last => ("current".into(), Some("yes")),
        Home::Here => ("current".into(), Some("no")),
        Home::At(name) => (format!("\"{name}\""), None),
    };
    with(&with(text, exe, "assign", Some(&at)), exe, "remember_workspace", last)
}

pub fn with_ignore(text: &str, exe: &str, on: bool) -> String {
    with(text, exe, "ignore", Some(if on { "yes" } else { "no" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::Config;

    #[test]
    fn the_last_choice_counts() {
        let zen = About { exe: "zen.exe".into(), ..About::default() };
        let say = |lines: &[&str]| {
            let mut c = Choices::default();
            lines.iter().for_each(|l| c.read(l).unwrap());
            (c.of(&zen), c.of(&About::default()), c.any())
        };
        assert_eq!(say(&[]), (false, false, false));
        assert_eq!(say(&["[exe=\"^zen\"]"]), (true, false, true));
        assert_eq!(say(&["yes", "[exe=\"^zen\"] no"]), (false, true, true));
        assert_eq!(say(&["[exe=\"^zen\"]", "no"]), (false, false, false));
        assert!(Choices::default().read("[exe=\"a\"] 5").is_err() && Choices::default().read("maybe").is_err());
    }

    #[test]
    fn a_new_choice_takes_the_place_of_the_old_one() {
        let mut t = with_home("", "Zen.exe", &Home::At("web 2".into()));
        t = with_home(&t, "steam.exe", &Home::At("8".into()));
        t = with_ignore(&t, "zen.exe", true);
        assert!(t.contains("assign [exe=\"^zen.exe$\"] \"web 2\"\n") && t.contains("ignore [exe=\"^zen.exe$\"] yes\n"));
        t = with_home(&with_ignore(&t, "zen.exe", false), "zen.exe", &Home::Last);
        assert_eq!(t.lines().count(), 5, "{t}");
        assert!(t.contains("assign [exe=\"^steam.exe$\"] \"8\"\n") && t.contains("remember_workspace [exe=\"^zen.exe$\"] yes\n"));
        assert_eq!(Config::parse(&t).problems, []);
    }
}
