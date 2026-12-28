//! Untrusted text (file names) in messages, labels and module names.
//!
//! On Unix a file name can hold any bytes but `/` and NUL, so it may not be UTF-8, and it can
//! hold newlines and terminal control sequences.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::path::Path;

use unicode_normalization::char::is_combining_mark;

/// `text` with every character that is not printable escaped, for terminals and labels
/// (`\n`, `\x1b`, `\u202e`). Printable text, `café` included, is unchanged.
pub fn display(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        push_escaped(&mut out, c);
    }
    out
}

/// A file name or path as text, with each undecodable byte written as `\xff`. Control
/// characters are kept; [`display`] escapes them.
pub fn os_text(name: &OsStr) -> String {
    let mut out = String::new();
    for chunk in name.as_encoded_bytes().utf8_chunks() {
        out.push_str(chunk.valid());
        for byte in chunk.invalid() {
            let _ = write!(out, "\\x{byte:02x}");
        }
    }
    out
}

pub fn path_text(path: &Path) -> String {
    os_text(path.as_os_str())
}

/// Print a message line to stderr with [`display`], so a file name in it cannot break the line
/// or send control sequences to the terminal.
pub fn report(message: &str) {
    eprintln!("{}", display(message));
}

fn push_escaped(out: &mut String, c: char) {
    if printable(c) {
        out.push(c);
        return;
    }
    let _ = match c {
        '\n' => write!(out, "\\n"),
        '\r' => write!(out, "\\r"),
        '\t' => write!(out, "\\t"),
        c if u32::from(c) <= 0xff => write!(out, "\\x{:02x}", u32::from(c)),
        c if u32::from(c) <= 0xffff => write!(out, "\\u{:04x}", u32::from(c)),
        c => write!(out, "\\U{:08x}", u32::from(c)),
    };
}

/// Whether `c` shows as itself. `char::escape_debug` knows, except that it also escapes accents
/// that combine with the character before them.
fn printable(c: char) -> bool {
    if c.is_ascii() {
        return !c.is_ascii_control();
    }
    is_combining_mark(c) || c.escape_debug().eq([c])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_escapes_only_what_is_not_printable() {
        for (text, shown) in [
            ("café/mod.py", "café/mod.py"),
            ("cafe\u{301}.py", "cafe\u{301}.py"),
            ("it's \"x\" \\ y", "it's \"x\" \\ y"),
            ("a\nb.py", "a\\nb.py"),
            ("\x1b[2Jx.py", "\\x1b[2Jx.py"),
            ("tab\there", "tab\\there"),
            ("evil\u{202e}yp.txt", "evil\\u202eyp.txt"),
            ("no\u{a0}break", "no\\xa0break"),
        ] {
            assert_eq!(display(text), shown);
        }
    }

    #[cfg(unix)]
    #[test]
    fn undecodable_bytes_are_shown_as_hex() {
        use std::os::unix::ffi::OsStrExt;
        assert_eq!(os_text(OsStr::from_bytes(b"bad-\xff.py")), "bad-\\xff.py");
    }
}
