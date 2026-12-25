//! Typed text as Windows delivers it: one UTF-16 unit per message.

/// The character a unit completes. One outside the basic plane, such as an emoji, comes as two
/// halves, of which the first waits in `high`.
pub fn character(high: &mut Option<u16>, unit: u16) -> Option<char> {
    if (0xD800..0xDC00).contains(&unit) {
        *high = Some(unit);
        return None;
    }
    match high.take() {
        Some(first) if (0xDC00..0xE000).contains(&unit) => char::decode_utf16([first, unit]).next()?.ok(),
        _ => char::from_u32(unit as u32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_halves_make_one_character() {
        let mut high = None;
        assert_eq!(character(&mut high, 'a' as u16), Some('a'));
        assert_eq!(character(&mut high, 0xD83D), None);
        assert_eq!(character(&mut high, 0xDE00), Some('😀'));
        // A half without its partner is dropped, and does not swallow what follows.
        assert_eq!(character(&mut high, 0xDE00), None);
        assert_eq!(character(&mut high, 0xD83D), None);
        assert_eq!(character(&mut high, 'b' as u16), Some('b'));
        assert_eq!(high, None);
    }
}
