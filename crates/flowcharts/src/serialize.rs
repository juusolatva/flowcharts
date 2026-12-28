//! JSON output of the IR. The format is versioned by [`crate::ir::SCHEMA_VERSION`].

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::path::Path;

use serde::{Serialize, Serializer, ser::Error as _};
use serde_json::value::RawValue;

use crate::ir::Document;

pub fn to_json(doc: &Document) -> serde_json::Result<String> {
    let mut text = serde_json::to_string_pretty(doc)?;
    text.push('\n');
    Ok(text)
}

/// Write a path as a JSON string that keeps the exact file name: what is not valid Unicode
/// becomes a lone-surrogate escape such as `\udcff`, as Python's `surrogateescape` has it.
pub fn path<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    match path.to_str() {
        Some(text) => serializer.serialize_str(text),
        None => RawValue::from_string(lossless_json(path.as_os_str()))
            .map_err(S::Error::custom)?
            .serialize(serializer),
    }
}

#[cfg(not(windows))]
fn lossless_json(name: &OsStr) -> String {
    let mut out = String::from("\"");
    for chunk in name.as_encoded_bytes().utf8_chunks() {
        push_json_text(&mut out, chunk.valid());
        for byte in chunk.invalid() {
            let _ = write!(out, "\\udc{byte:02x}");
        }
    }
    out.push('"');
    out
}

#[cfg(windows)]
fn lossless_json(name: &OsStr) -> String {
    use std::os::windows::ffi::OsStrExt;
    let mut out = String::from("\"");
    for unit in char::decode_utf16(name.encode_wide()) {
        match unit {
            Ok(c) => push_json_text(&mut out, c.encode_utf8(&mut [0; 4])),
            Err(e) => {
                let _ = write!(out, "\\u{:04x}", e.unpaired_surrogate());
            }
        }
    }
    out.push('"');
    out
}

/// `text` escaped as inside a JSON string, without the quotes.
fn push_json_text(out: &mut String, text: &str) {
    let quoted = serde_json::Value::from(text).to_string();
    out.push_str(&quoted[1..quoted.len() - 1]);
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use super::*;

    #[test]
    fn undecodable_path_bytes_become_surrogate_escapes() {
        let doc = Document {
            source: Path::new(OsStr::from_bytes(b"a\"\n\xff.py")).into(),
            language: "python",
            functions: Vec::new(),
            module_name: String::new(),
            module: None,
            schema_version: 3,
        };
        let text = to_json(&doc).unwrap();
        assert!(text.contains(r#""source": "a\"\n\udcff.py","#), "{text}");
        assert!(text.contains("\"functions\": [],\n"));
        assert!(text.ends_with("}\n"));
    }
}
