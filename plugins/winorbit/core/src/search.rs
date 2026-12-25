/// Fuzzy score of `q` (already lower-case) against `text`. None when it does not match.
pub fn score(q: &str, text: &str) -> Option<f64> {
    if q.is_empty() {
        return Some(0.0);
    }
    let t = text.to_lowercase();
    let len = t.chars().count() as f64;
    let tight = 10.0 * q.chars().count() as f64 / len.max(1.0);
    if t.starts_with(q) {
        return Some(100.0 + tight);
    }
    if let Some(i) = t.find(q) {
        let boundary = t[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        return Some(if boundary { 80.0 } else { 45.0 } + tight);
    }
    // Initials ("vsc" -> Visual Studio Code).
    let initials: String = t
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .collect();
    if q.len() > 1 && initials.starts_with(q) {
        return Some(70.0 + tight);
    }
    // Every word of the query somewhere in the text.
    if q.contains(' ') && q.split_whitespace().all(|w| t.contains(w)) {
        return Some(40.0 + tight);
    }
    // Subsequence, only when it is reasonably dense.
    let mut chars = t.char_indices();
    let (mut first, mut last) = (None, 0);
    for c in q.chars() {
        let (i, _) = chars.find(|&(_, x)| x == c)?;
        first.get_or_insert(i);
        last = i;
    }
    let span = last - first.unwrap_or(0) + 1;
    (q.len() >= 3 && span <= q.len() * 2).then_some(15.0 + tight)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_prefix_over_word_over_substring() {
        let s = |t| score("code", t).unwrap();
        assert!(s("Code Runner") > s("Visual Studio Code"));
        assert!(s("Visual Studio Code") > s("Xcoder"));
    }

    #[test]
    fn matches_initials_and_rejects_noise() {
        assert!(score("vsc", "Visual Studio Code").is_some());
        assert!(score("term", "Windows Terminal").is_some());
        assert!(score("zqx", "Windows Terminal").is_none());
        assert!(score("wtl", "Windows Update Settings Tool List").is_none());
    }
}
