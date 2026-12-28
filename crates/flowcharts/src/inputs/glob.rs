//! Shell-style patterns, with the rules of Python's `fnmatch.fnmatchcase`: `*` and `?` also
//! match `/`.

/// Whether the whole of `text` matches `pattern` (`*`, `?`, `[seq]`, `[!seq]`).
pub fn matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    // Where to continue when a later part fails: after the last `*`, one character further.
    let mut retry: Option<(usize, usize)> = None;
    while t < text.len() {
        if pattern.get(p) == Some(&'*') {
            p += 1;
            retry = Some((p, t));
        } else if let Some(next) = match_one(&pattern, p, text[t]) {
            p = next;
            t += 1;
        } else if let Some((star, from)) = retry {
            p = star;
            t = from + 1;
            retry = Some((star, t));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// Match `c` against the pattern element at `p`; the position after it when it matches.
fn match_one(pattern: &[char], p: usize, c: char) -> Option<usize> {
    let (matched, next) = match pattern.get(p)? {
        '?' => (true, p + 1),
        '[' => match set_end(pattern, p + 1) {
            Some(end) => (in_set(&pattern[p + 1..end], c), end + 1),
            None => (c == '[', p + 1),
        },
        other => (c == *other, p + 1),
    };
    matched.then_some(next)
}

/// The position of the `]` that closes the set starting at `start`. A `]` first in the set is
/// an ordinary character.
fn set_end(pattern: &[char], start: usize) -> Option<usize> {
    let negated = usize::from(pattern.get(start) == Some(&'!'));
    let first = start + negated;
    let skip = first + usize::from(pattern.get(first) == Some(&']'));
    (skip..pattern.len()).find(|&i| pattern[i] == ']')
}

fn in_set(set: &[char], c: char) -> bool {
    let (negated, mut set) = match set {
        ['!', rest @ ..] => (true, rest),
        _ => (false, set),
    };
    let mut found = false;
    loop {
        set = match set {
            [low, '-', high, rest @ ..] => {
                found |= (*low..=*high).contains(&c);
                rest
            }
            [one, rest @ ..] => {
                found |= c == *one;
                rest
            }
            [] => return found != negated,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn follows_fnmatch() {
        for (pattern, text, expected) in [
            ("*_pb2.py", "x_pb2.py", true),
            ("*_pb2.py", "x_pb2.pyi", false),
            ("pkg/*", "pkg/sub/s.py", true),
            ("*a*b", "xaybzb", true),
            ("*a*b", "xaybz", false),
            ("?.py", "é.py", true),
            ("?.py", ".py", false),
            ("[a-c]x", "bx", true),
            ("[!a-c]x", "bx", false),
            ("[]]", "]", true),
            ("[!]]", "a", true),
            ("[a-]", "-", true),
            ("[x", "[x", true),
            ("PKG", "pkg", false),
            ("**", "", true),
            ("", "", true),
        ] {
            assert_eq!(matches(pattern, text), expected, "{pattern} {text}");
        }
    }
}
