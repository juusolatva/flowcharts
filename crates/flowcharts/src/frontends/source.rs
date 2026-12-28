//! Decoded source text, the tree-sitter parse of it, label text and node locations.

use std::path::{Path, PathBuf};

use tree_sitter::{Language, Node, Parser, Tree, TreeCursor};

use super::SourceError;
use super::syntax::{children, is_extra};
use crate::ir::SourceLocation;

// A line break between tokens is dropped (not replaced by one space) next to these.
const NO_SPACE_AFTER: &[u8] = b"([{";
const NO_SPACE_BEFORE: &[u8] = b")]},.";

/// A parsed file. Tree-sitter's byte columns are UTF-8 byte offsets into `text`.
pub struct Source {
    pub path: PathBuf,
    pub text: String,
    pub tree: Tree,
    /// Node kinds copied as written, whatever they contain (string literals).
    verbatim: &'static [&'static str],
}

impl Source {
    pub fn parse(
        text: String,
        path: &Path,
        language: &Language,
        verbatim: &'static [&'static str],
    ) -> Result<Self, SourceError> {
        let mut parser = Parser::new();
        parser
            .set_language(language)
            .map_err(|e| SourceError::new(path, format!("cannot load the grammar: {e}")))?;
        let tree = parser
            .parse(&text, None)
            .ok_or_else(|| SourceError::new(path, "cannot parse source"))?;
        Ok(Self {
            path: path.into(),
            text,
            tree,
            verbatim,
        })
    }

    /// The node's exact text.
    pub fn raw(&self, node: Node<'_>) -> &str {
        &self.text[node.byte_range()]
    }

    /// The node's source with comments and continuations removed and line breaks between tokens
    /// joined by one space (none next to brackets, commas and dots). Same-line spacing and
    /// string literals are kept verbatim.
    pub fn label(&self, node: Node<'_>) -> String {
        let mut out = String::new();
        let mut previous: Option<Node<'_>> = None;
        let mut dropped = false; // an extra sat in the gap (so the gap is whitespace)
        for token in self.tokens(node) {
            if is_extra(token) {
                dropped = true;
                continue;
            }
            out.push_str(previous.map_or("", |previous| self.gap(previous, token, dropped)));
            out.push_str(self.raw(token));
            previous = Some(token);
            dropped = false;
        }
        out
    }

    /// The label of `node`'s child in `field`, or nothing.
    pub fn field_label(&self, node: Node<'_>, field: &str) -> String {
        node.child_by_field_name(field)
            .map(|child| self.label(child))
            .unwrap_or_default()
    }

    /// The tokens of `node` in source order, comments included; a verbatim node counts as one
    /// token.
    fn tokens<'t>(&self, node: Node<'t>) -> Vec<Node<'t>> {
        let mut out = Vec::new();
        let mut cursor = node.walk();
        loop {
            let current = cursor.node();
            if !self.verbatim.contains(&current.kind()) && cursor.goto_first_child() {
                continue;
            }
            out.push(current);
            if !goto_next(&mut cursor) {
                return out;
            }
        }
    }

    /// What a label has between two tokens. A line break becomes one space, or nothing next to
    /// a bracket, comma or dot (so a wrapped call reads `g(1, 2)`).
    fn gap(&self, previous: Node<'_>, token: Node<'_>, dropped: bool) -> &str {
        let gap = &self.text[previous.end_byte()..token.start_byte()];
        let is_break = dropped || gap.contains('\n');
        if gap.is_empty() || !is_break {
            return gap;
        }
        let ends_with = |set: &[u8]| {
            self.raw(previous)
                .bytes()
                .last()
                .is_some_and(|b| set.contains(&b))
        };
        let starts_with = |set: &[u8]| {
            self.raw(token)
                .bytes()
                .next()
                .is_some_and(|b| set.contains(&b))
        };
        let joined = ends_with(NO_SPACE_AFTER) || starts_with(NO_SPACE_BEFORE);
        if joined { "" } else { " " }
    }

    /// From the node's start to its last token that is not a comment (blocks swallow trailing
    /// comments).
    pub fn location(&self, node: Node<'_>) -> SourceLocation {
        let mut last = node;
        while let Some(child) = children(last).into_iter().rfind(|c| c.kind() != "comment") {
            last = child;
        }
        let (start, end) = (node.start_position(), last.end_position());
        SourceLocation {
            line: start.row + 1,
            column: start.column,
            end_line: end.row + 1,
            end_column: end.column,
        }
    }
}

/// Move to the next node that is not below the current one; `false` at the end.
fn goto_next(cursor: &mut TreeCursor<'_>) -> bool {
    while !cursor.goto_next_sibling() {
        if !cursor.goto_parent() {
            return false;
        }
    }
    true
}

/// Reject what no text file holds.
pub fn check_bytes(raw: &[u8], path: &Path) -> Result<(), SourceError> {
    if raw.contains(&0) {
        return Err(SourceError::new(
            path,
            "source code cannot contain null bytes",
        ));
    }
    Ok(())
}

pub fn decode_utf8(raw: &[u8], path: &Path) -> Result<String, SourceError> {
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    match std::str::from_utf8(raw) {
        Ok(text) => Ok(normalize_newlines(text)),
        Err(e) => {
            let line = 1 + raw[..e.valid_up_to()]
                .iter()
                .filter(|b| **b == b'\n')
                .count();
            let message = format!("cannot decode source: invalid UTF-8 on line {line}");
            Err(SourceError::new(path, message))
        }
    }
}

/// `text` with `\r\n` and lone `\r` as `\n`.
pub fn normalize_newlines(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    }
}
