//! `[class="^Notepad$" title="..."]`: which windows a rule is for.
use super::command::Command;

/// What is known of a window when it opens.
#[derive(Debug, Clone, Default)]
pub struct About {
    pub class: String,
    pub title: String,
    /// The program's file name, as `notepad.exe`.
    pub exe: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Criteria {
    pub class: Option<String>,
    pub title: Option<String>,
    pub exe: Option<String>,
    pub mark: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub when: Criteria,
    pub run: Vec<Command>,
}

impl Criteria {
    /// Reads `[...]` and returns what follows it.
    pub fn parse(s: &str) -> Result<(Self, &str), String> {
        let mut rest = s.trim().strip_prefix('[').ok_or("a rule starts with [")?.trim_start();
        let mut c = Self::default();
        loop {
            if let Some(after) = rest.strip_prefix(']') {
                let empty = c == Self::default();
                return if empty { Err("[ ] needs class, title, exe or con_mark".into()) } else { Ok((c, after.trim())) };
            }
            let (key, after) = rest.split_once('=').ok_or("a rule ends with ]")?;
            let after = after.trim_start().strip_prefix('"').ok_or("values in a rule are in quotes")?;
            let (value, after) = after.split_once('"').ok_or("a quote is missing")?;
            let field = match key.trim() {
                "class" => &mut c.class,
                "title" => &mut c.title,
                "exe" | "instance" => &mut c.exe,
                "con_mark" => &mut c.mark,
                other => return Err(format!("cannot look at \"{other}\", only class, title, exe and con_mark")),
            };
            *field = Some(value.to_string());
            rest = after.trim_start();
        }
    }

    pub fn fits(&self, w: &About, marks: &[String]) -> bool {
        let ok = |want: &Option<String>, have: &str| want.as_ref().is_none_or(|p| like(p, have));
        ok(&self.class, &w.class) && ok(&self.title, &w.title) && ok(&self.exe, &w.exe) && self.mark.as_ref().is_none_or(|p| marks.iter().any(|m| like(p, m)))
    }
}

/// The part of regular expressions such rules use: `^`, `$`, `.*`, `|` and `\`. Capitals make no difference.
fn like(pattern: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    let pattern = pattern.strip_prefix("(?i)").unwrap_or(pattern).to_lowercase();
    pattern.split('|').any(|p| {
        let (start, p) = p.strip_prefix('^').map_or((false, p), |p| (true, p));
        let (end, p) = p.strip_suffix('$').map_or((false, p), |p| (true, p));
        let parts: Vec<String> = p.split(".*").map(|s| s.replace('\\', "")).collect();
        let mut at = 0;
        for (i, part) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            if i == 0 && start {
                if !text.starts_with(part.as_str()) {
                    return false;
                }
                at = part.len();
                if last && end {
                    return text.len() == at;
                }
            } else if last && end {
                return text.len() >= at + part.len() && text.ends_with(part.as_str());
            } else {
                match text[at..].find(part.as_str()) {
                    Some(n) => at += n + part.len(),
                    None => return false,
                }
            }
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_match_as_expected() {
        for (p, t, want) in [
            ("note", "Notepad", true),
            ("^note$", "Notepad", false),
            ("^Notepad$", "notepad", true),
            ("^a.*z$", "a to z", true),
            ("^a.*z$", "a to z!", false),
            ("^a.*a$", "a", false),
            ("steam|discord", "Discord", true),
            (r"calc\.exe$", "calc.exe", true),
            ("", "anything", true),
        ] {
            assert_eq!(like(p, t), want, "{p} {t}");
        }
    }

    #[test]
    fn a_rule_is_read_with_what_follows() {
        let (c, rest) = Criteria::parse("[class=\"X\" title=\"a b\"] floating enable").unwrap();
        assert_eq!((c.class.as_deref(), c.title.as_deref(), rest), (Some("X"), Some("a b"), "floating enable"));
        assert!(c.fits(&About { class: "x".into(), title: "A B c".into(), ..About::default() }, &[]));
        assert!(!c.fits(&About { class: "x".into(), ..About::default() }, &[]));
        for bad in ["class=\"x\"", "[class=x]", "[con_id=\"1\"]", "[class=\"x\"", "[]"] {
            assert!(Criteria::parse(bad).is_err(), "{bad}");
        }
    }
}
