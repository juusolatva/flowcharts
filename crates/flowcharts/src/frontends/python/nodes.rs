//! Small queries on nodes shared by the statement converter and module charts: docstrings,
//! assigned values, type-alias statements and always-true conditions.

use tree_sitter::Node;

use crate::frontends::source::Source;
use crate::frontends::syntax::{children, field, named, only};

/// A statement's expression without the parentheses around it.
fn unparenthesized(mut node: Node<'_>) -> Node<'_> {
    while node.kind() == "parenthesized_expression" {
        match only(&named(node)) {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

/// The parts of a string literal (several when they are written side by side).
fn string_parts(node: Node<'_>) -> Vec<Node<'_>> {
    match node.kind() {
        "concatenated_string" => named(node),
        _ => vec![node],
    }
}

/// Whether the string has a prefix with one of `letters` (in lower case).
fn has_prefix(string: Node<'_>, letters: &[char], src: &Source) -> bool {
    string.child(0).is_some_and(|start| {
        let prefix = src.raw(start).to_ascii_lowercase();
        prefix.contains(letters)
    })
}

pub fn is_docstring(stmt: Node<'_>, src: &Source) -> bool {
    if stmt.kind() != "expression_statement" {
        return false;
    }
    let Some(value) = only(&named(stmt)) else {
        return false;
    };
    // Python does not treat f-strings and bytes as docstrings.
    string_parts(unparenthesized(value))
        .into_iter()
        .all(|part| part.kind() == "string" && !has_prefix(part, &['f', 'b', 't'], src))
}

/// The value an assignment stores. Chained assignments (`a = b = v`) nest on the right, and
/// only the final value counts.
pub fn assigned_value(assignment: Node<'_>) -> Option<Node<'_>> {
    let mut value = field(assignment, "right")?;
    while value.kind() == "assignment" {
        value = field(value, "right")?;
    }
    Some(value)
}

/// A real `type X = ...` statement has a name (or `Name[T]`) on the left; the grammar reads
/// `type(x).a = v` as one too.
pub fn is_type_alias(node: Node<'_>) -> bool {
    field(node, "left")
        .and_then(|left| left.named_child(0))
        .is_some_and(|target| matches!(target.kind(), "identifier" | "generic_type"))
}

/// Whether a condition is a single truthy constant: `while True:` exits only through `break`,
/// and `if True:` always runs its first block.
pub fn always_true(condition: Node<'_>, src: &Source) -> bool {
    let value = unparenthesized(condition);
    match value.kind() {
        "true" | "ellipsis" => true,
        "integer" | "float" => is_nonzero(src.raw(value)),
        "string" | "concatenated_string" => {
            let parts = string_parts(value);
            parts.iter().all(|p| !has_prefix(*p, &['f', 't'], src))
                && parts.iter().any(|p| !is_empty_string(*p, src))
        }
        _ => false,
    }
}

/// Whether a number literal's value is not zero. A float can be too small to be anything else
/// (`1e-999`); an integer has no limit, so its digits decide.
fn is_nonzero(literal: &str) -> bool {
    let text = literal.to_ascii_lowercase().replace('_', "");
    let based = ["0x", "0b", "0o"].iter().find_map(|p| text.strip_prefix(p));
    if let Some(digits) = based {
        return digits.contains(|c| c != '0');
    }
    let number = text.trim_end_matches('j');
    if number.contains(['.', 'e']) {
        return number.parse::<f64>().is_ok_and(|value| value != 0.0);
    }
    number.contains(|c| c != '0')
}

/// Whether nothing is left of a string literal once it is evaluated.
fn is_empty_string(string: Node<'_>, src: &Source) -> bool {
    // From the text, since the grammar can count a last `\` line as part of the closing quotes.
    let start = string.child(0).map_or("", |start| src.raw(start));
    let quotes = start.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let text = src.raw(string);
    let content = text.strip_prefix(start).unwrap_or(text);
    let content = content.strip_suffix(quotes).unwrap_or(content);
    // A backslash at the end of a line joins it with the next one.
    let joined = !has_prefix(string, &['r'], src);
    content.is_empty() || (joined && content.replace("\\\n", "").is_empty())
}

/// Whether the statement at `node` always runs once its module's or function's body does: it
/// sits in that body directly or through `finally` blocks and the first block of `if True:`
/// (or another truthy constant) only. A `with` body does not count: its context manager can
/// swallow the exception (`with suppress(ImportError):`).
pub fn always_runs(node: Node<'_>, src: &Source) -> bool {
    let mut child = node;
    while let Some(parent) = child.parent() {
        let runs = match parent.kind() {
            "module" | "function_definition" => return true,
            "block" | "finally_clause" => true,
            "try_statement" => child.kind() == "finally_clause",
            "if_statement" => {
                field(parent, "consequence") == Some(child)
                    && field(parent, "condition").is_some_and(|c| always_true(c, src))
            }
            _ => false,
        };
        if !runs {
            return false;
        }
        child = parent;
    }
    true
}

/// The children after the `after` keyword, up to the first child whose kind (or field name) is
/// in `until`.
pub fn between<'t>(node: Node<'t>, after: &str, until: &[&str]) -> Vec<Node<'t>> {
    let stop = until
        .iter()
        .filter_map(|name| field(node, name))
        .map(|n| n.start_byte())
        .min();
    children(node)
        .into_iter()
        .skip_while(|child| child.kind() != after)
        .skip(1)
        .take_while(|child| {
            !until.contains(&child.kind()) && stop.is_none_or(|stop| child.start_byte() < stop)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn is_always_true(condition: &str) -> bool {
        let text = format!("while {condition}:\n    pass\n");
        let language = tree_sitter_python::LANGUAGE.into();
        let src = Source::parse(text, Path::new("t.py"), &language, &["string"]).unwrap();
        let statement = src.tree.root_node().named_child(0).unwrap();
        always_true(field(statement, "condition").unwrap(), &src)
    }

    #[test]
    fn numbers_are_true_unless_their_value_is_zero() {
        let truthy = "1 0x0e 0b1 0o7 1_000 1. .5 1.e5 0.0_1 1e999 5e-324 1j 0XE 1J";
        for number in truthy.split(' ') {
            assert!(is_always_true(number), "{number}");
        }
        let falsy = "0 0_0 0x0 0b0 0o0 0.0 0e5 0j 1e-999 1E-400 1e-999j";
        for number in falsy.split(' ') {
            assert!(!is_always_true(number), "{number}");
        }
    }

    #[test]
    fn strings_are_true_unless_they_are_empty() {
        for string in ["'a'", "b'a'", "'' 'a'", "'''\\\\\n'''", "r'\\\n'"] {
            assert!(is_always_true(string), "{string}");
        }
        for string in ["''", "b''", "'' ''", "'\\\n'", "f'a'"] {
            assert!(!is_always_true(string), "{string}");
        }
    }
}
