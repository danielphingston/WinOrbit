//! The lines of a config file: long ones that go on in the next, and the variables in them.
const MAX_LINE_BYTES: usize = 8 * 1024;

/// The lines that say something, with those that end in `\` joined to the next.
pub fn joined(text: &str) -> Vec<(usize, String)> {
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
pub fn fill(line: &str, vars: &[(String, String)]) -> Option<String> {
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
