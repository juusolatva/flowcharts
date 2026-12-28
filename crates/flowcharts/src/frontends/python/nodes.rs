//! Small queries on nodes shared by the statement converter and module charts: docstrings,
//! assigned values, type-alias statements and always-true conditions.

use tree_sitter::Node;

use crate::frontends::source::Source;
use crate::frontends::syntax::{child_of_kind, children, field, named, only};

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
                && parts
                    .iter()
                    .any(|p| child_of_kind(*p, "string_content").is_some())
        }
        _ => false,
    }
}

/// Whether a number literal has a digit other than 0 before any exponent.
fn is_nonzero(literal: &str) -> bool {
    let text = literal.to_ascii_lowercase();
    if let Some(hex) = text.strip_prefix("0x") {
        return hex.contains(|c| c != '0' && c != '_');
    }
    let digits = text.trim_start_matches("0b").trim_start_matches("0o");
    digits
        .chars()
        .take_while(|c| *c != 'e')
        .any(|c| matches!(c, '1'..='9'))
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
