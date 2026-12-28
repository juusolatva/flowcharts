//! Decode Python source bytes, honouring byte order marks and coding cookies (PEP 263).

use std::path::Path;

use encoding_rs::Encoding;

use crate::frontends::SourceError;
use crate::frontends::source::{check_bytes, decode_utf8, normalize_newlines};
use crate::text::display;

pub fn decode(raw: &[u8], path: &Path) -> Result<String, SourceError> {
    check_bytes(raw, path)?;
    let Some(name) = coding_cookie(raw).filter(|name| !is_utf8(name)) else {
        return decode_utf8(raw, path);
    };
    let fail = |problem: String| SourceError::new(path, format!("cannot decode source: {problem}"));
    if raw.starts_with(b"\xef\xbb\xbf") {
        let shown = display(&name);
        return Err(fail(format!(
            "encoding '{shown}' with a UTF-8 byte order mark"
        )));
    }
    let text = match name.as_str() {
        "latin-1" | "latin1" | "iso-8859-1" | "iso8859-1" | "iso-latin-1" | "l1" => {
            Some(raw.iter().map(|&byte| char::from(byte)).collect())
        }
        "ascii" | "us-ascii" => std::str::from_utf8(raw)
            .ok()
            .filter(|text| text.is_ascii())
            .map(str::to_owned),
        _ => Encoding::for_label(name.as_bytes())
            .filter(|encoding| encoding.is_ascii_compatible())
            .ok_or_else(|| fail(format!("unknown encoding '{}'", display(&name))))?
            .decode_without_bom_handling_and_without_replacement(raw)
            .map(Into::into),
    };
    text.map(|text| normalize_newlines(&text))
        .ok_or_else(|| fail(format!("it is not valid {}", display(&name))))
}

fn is_utf8(name: &str) -> bool {
    matches!(name, "utf-8" | "utf8" | "utf-8-sig") || name.starts_with("utf-8-")
}

/// The encoding named by a `coding:` comment in the first two lines, lower-cased and with `-`
/// for `_`. The second line counts only when the first is blank or a comment. Lines end at `\n`
/// alone, as for Python's `tokenize.detect_encoding`.
fn coding_cookie(raw: &[u8]) -> Option<String> {
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    for line in raw.split(|&b| b == b'\n').take(2) {
        let line = String::from_utf8_lossy(line);
        let code = line.trim_start_matches([' ', '\t', '\x0c']);
        if let Some(comment) = code.strip_prefix('#') {
            if let Some(name) = cookie_in(comment) {
                return Some(name);
            }
        } else if !code.is_empty() && !code.starts_with('\r') {
            return None;
        }
    }
    None
}

/// The name in the first `coding[:=][ \t]*([-\w.]+)` of a comment.
fn cookie_in(comment: &str) -> Option<String> {
    comment.match_indices("coding").find_map(|(at, word)| {
        let rest = comment[at + word.len()..].strip_prefix([':', '='])?;
        let name: String = rest
            .trim_start_matches([' ', '\t'])
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        (!name.is_empty()).then(|| name.to_lowercase().replace('_', "-"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(raw: &[u8]) -> String {
        decode(raw, Path::new("t.py")).unwrap()
    }

    fn error(raw: &[u8]) -> String {
        decode(raw, Path::new("t.py")).unwrap_err().to_string()
    }

    #[test]
    fn cookies_and_byte_order_marks() {
        assert!(text(b"# -*- coding: latin-1 -*-\nx = '\xe9'\n").ends_with("x = 'é'\n"));
        assert!(
            text(b"#!/bin/python\n# vim: set fileencoding=cp1252 :\nx = '\x80'\n").contains('€')
        );
        assert!(text(b"# coding: euc_jp\nx = '\xa4\xa2'\n").contains('あ'));
        assert_eq!(text(b"\xef\xbb\xbfx = 1\n"), "x = 1\n");
        assert_eq!(text(b"\xef\xbb\xbf# coding: utf-8\n"), "# coding: utf-8\n");
    }

    /// The lines end at `\n` alone, as for Python's `tokenize`.
    #[test]
    fn a_cookie_on_the_second_line_is_found_with_any_newlines() {
        for first in ["#!/bin/python\r\n", "\r\n", " \t\r\n", "#!/bin/python\r"] {
            let source = [first.as_bytes(), b"# coding: latin-1\r\nx = '\xe9'\r\n"].concat();
            assert!(text(&source).ends_with("x = 'é'\n"), "{first:?}");
        }
    }

    #[test]
    fn other_bytes_around_a_cookie_are_not_part_of_it() {
        let source = "# coding: latin-1é\n".as_bytes();
        assert!(text(source).starts_with("# coding: latin-1Ã"));
        assert!(text(b"# caf\xe9\n# coding: latin-1\n").starts_with("# café"));
    }

    #[test]
    fn a_cookie_after_code_is_a_comment() {
        assert_eq!(text(b"x = 1\n# coding: nope\n"), "x = 1\n# coding: nope\n");
    }

    #[test]
    fn newlines_are_normalised() {
        assert_eq!(text(b"a\r\nb\rc\n"), "a\nb\nc\n");
    }

    #[test]
    fn bad_sources_are_errors() {
        let prefix = "t.py: error: cannot decode source:";
        assert_eq!(
            error(b"# coding: nope\nx = 1\n"),
            format!("{prefix} unknown encoding 'nope'")
        );
        assert_eq!(
            error(b"x = 1\ny = '\xff'\n"),
            format!("{prefix} invalid UTF-8 on line 2")
        );
        assert_eq!(
            error(b"# coding: ascii\n# \xc3\xa9\n"),
            format!("{prefix} it is not valid ascii")
        );
        assert!(error(b"\xef\xbb\xbf# coding: latin-1\n").contains("byte order mark"));
        assert!(error(b"x = 1\x00\n").contains("null bytes"));
    }
}
