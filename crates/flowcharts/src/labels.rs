//! Label text helpers shared by all frontends.

const ELLIPSIS: char = '…';

/// Collapse whitespace runs to single spaces and truncate to `max_length` characters with an
/// ellipsis.
pub fn shorten(text: &str, max_length: usize) -> String {
    let mut words = text.split_whitespace();
    let mut out = String::with_capacity(text.len());
    if let Some(first) = words.next() {
        out.push_str(first);
    }
    for word in words {
        out.push(' ');
        out.push_str(word);
    }
    if out.chars().nth(max_length).is_some() {
        let kept = max_length.saturating_sub(1);
        let end = out.char_indices().nth(kept).map_or(out.len(), |(i, _)| i);
        out.truncate(end);
        out.push(ELLIPSIS);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::shorten;

    #[test]
    fn collapses_whitespace() {
        assert_eq!(shorten("  a \n\t b  ", 60), "a b");
        assert_eq!(shorten("", 60), "");
    }

    #[test]
    fn truncates_by_character_with_an_ellipsis() {
        assert_eq!(shorten("abcdef", 6), "abcdef");
        assert_eq!(shorten("abcdefg", 6), "abcde…");
        assert_eq!(shorten("ééééé", 4), "ééé…");
        assert_eq!(shorten("abc", 1), "…");
    }
}
