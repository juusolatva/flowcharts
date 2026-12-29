//! Go import declarations and the call targets a call through an import may reach.

use tree_sitter::Node;
use unicode_normalization::UnicodeNormalization;

use crate::frontends::source::Source;
use crate::frontends::syntax::field;
use crate::frontends::{MAX_CANDIDATES, is_overlong};
use crate::ir::CallRef;

/// The local name and the path of an `import_spec`. Blank (`_`) and dot (`.`) imports have no
/// name to call through, and overlong paths are not resolved.
pub fn alias_and_path(spec: Node<'_>, src: &Source) -> Option<(String, String)> {
    let path_node = field(spec, "path")?;
    let raw = src.raw(path_node);
    let path = match path_node.kind() {
        "raw_string_literal" => raw.trim_matches('`').to_owned(),
        _ => unescape(raw.strip_prefix('"')?.strip_suffix('"')?),
    };
    let alias = match field(spec, "name") {
        Some(name) if matches!(name.kind(), "blank_identifier" | "dot") => return None,
        Some(name) => src.raw(name).to_owned(),
        None => default_alias(&path)?.to_owned(),
    };
    (!path.is_empty() && !is_overlong(&path) && !alias.is_empty()).then_some((alias, path))
}

/// The value of an interpreted string literal's contents. An invalid escape is kept as written.
fn unescape(text: &str) -> String {
    let mut out: Vec<u8> = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.extend(&rest.as_bytes()[..at]);
        rest = &rest[at..];
        let length = match escape(&rest[1..]) {
            Some((bytes, length)) => {
                out.extend(bytes);
                1 + length
            }
            None => {
                out.push(b'\\');
                1
            }
        };
        rest = &rest[length..];
    }
    out.extend(rest.as_bytes());
    String::from_utf8_lossy(&out).into_owned()
}

/// The bytes that the escape after a backslash stands for, and its length.
fn escape(text: &str) -> Option<(Vec<u8>, usize)> {
    let digits = |from: usize, to: usize, radix: u32| {
        let digits = text.get(from..to)?;
        let valid = digits.chars().all(|c| c.is_digit(radix));
        u32::from_str_radix(digits, radix).ok().filter(|_| valid)
    };
    let unicode = |to: usize| {
        let c = char::from_u32(digits(1, to, 16)?)?;
        Some((c.to_string().into_bytes(), to))
    };
    let simple = |byte: u8| Some((vec![byte], 1));
    match text.chars().next()? {
        'a' => simple(0x07),
        'b' => simple(0x08),
        'f' => simple(0x0c),
        'n' => simple(b'\n'),
        'r' => simple(b'\r'),
        't' => simple(b'\t'),
        'v' => simple(0x0b),
        '\\' => simple(b'\\'),
        '"' => simple(b'"'),
        'x' => Some((vec![u8::try_from(digits(1, 3, 16)?).ok()?], 3)),
        'u' => unicode(5),
        'U' => unicode(9),
        _ => Some((vec![u8::try_from(digits(0, 3, 8)?).ok()?], 3)),
    }
}

fn segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|s| !s.is_empty()).collect()
}

/// The last path segment, or the one before a major version (`gin` for `gin/v2`).
fn default_alias(path: &str) -> Option<&str> {
    match segments(path).as_slice() {
        [.., name, version] if is_major_version(version) => Some(name),
        [.., name] => Some(name),
        [] => None,
    }
}

/// `v2` and later, without leading zeros.
fn is_major_version(segment: &str) -> bool {
    segment.strip_prefix('v').is_some_and(|number| {
        number.bytes().all(|b| b.is_ascii_digit())
            && !matches!(number, "" | "1")
            && !number.starts_with('0')
    })
}

/// Candidates for `qualname` in any of `paths`: every suffix of each path, the longest first
/// (`go.mod` is not read), then `./<alias>` for a package at the scan root. Only
/// the first [`MAX_CANDIDATES`] are made, and an overlong `qualname` gives none.
pub fn candidates(paths: &[String], qualname: &str) -> Vec<CallRef> {
    let mut out: Vec<CallRef> = Vec::new();
    if is_overlong(qualname) {
        return out;
    }
    for path in paths {
        let path: String = path.nfc().collect();
        let segments = segments(&path);
        let suffixes = (0..segments.len()).map(|i| segments[i..].join("/"));
        let root = default_alias(&path).map(|alias| format!("./{alias}"));
        for module in suffixes.chain(root) {
            let candidate = CallRef::new(module, qualname);
            if !out.contains(&candidate) {
                out.push(candidate);
            }
            if out.len() == MAX_CANDIDATES {
                return out;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_in_import_paths() {
        assert_eq!(unescape(r"a\x2fb\u00e9\057c\t"), "a/bé/c\t");
        assert_eq!(unescape(r"bad\q\xzz\ud800\777"), r"bad\q\xzz\ud800\777");
        assert_eq!(unescape(r"é\+12"), r"é\+12");
    }

    #[test]
    fn default_aliases_skip_major_versions() {
        for (path, alias) in [
            ("example.com/app/auth", Some("auth")),
            ("example.com/gin/v2", Some("gin")),
            ("example.com/gin/v1", Some("v1")),
            ("example.com/gin/v02", Some("v02")),
            ("v2", Some("v2")),
            ("/", None),
        ] {
            assert_eq!(default_alias(path), alias, "{path}");
        }
    }

    #[test]
    fn candidates_are_path_suffixes_then_the_scan_root() {
        let modules: Vec<_> = candidates(&["example.com/app/auth".into()], "Login")
            .into_iter()
            .map(|r| r.module)
            .collect();
        assert_eq!(
            modules,
            ["example.com/app/auth", "app/auth", "auth", "./auth"]
        );
    }
}
