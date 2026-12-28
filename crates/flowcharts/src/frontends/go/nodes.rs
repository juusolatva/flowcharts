//! Small queries on Go nodes, and tracking of redeclared built-in names.

use std::ops::BitOr;

use tree_sitter::Node;

use crate::frontends::source::Source;
use crate::frontends::syntax::{child_of_kind, children, field, fields, named, only};

/// Which built-in names that affect control flow are redeclared (so `panic()` may be an
/// ordinary call, and `for true` may end).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shadowed {
    pub panic_: bool,
    pub true_: bool,
}

impl BitOr for Shadowed {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self {
            panic_: self.panic_ || other.panic_,
            true_: self.true_ || other.true_,
        }
    }
}

impl Shadowed {
    fn by_names<'s>(names: impl IntoIterator<Item = &'s str>) -> Self {
        names.into_iter().fold(Self::default(), |found, name| Self {
            panic_: found.panic_ || name == "panic",
            true_: found.true_ || name == "true",
        })
    }

    /// The names a statement (or the root's or a clause's) declares directly.
    pub fn by(node: Node<'_>, src: &Source) -> Self {
        let Some(node) = unlabeled(node) else {
            return Self::default();
        };
        match node.kind() {
            "short_var_declaration" => Self::by_left(node, src),
            "range_clause" | "receive_statement" if child_of_kind(node, ":=").is_some() => {
                Self::by_left(node, src)
            }
            "var_declaration" | "const_declaration" | "type_declaration" => {
                Self::by_specs(node, src)
            }
            "function_declaration" => Self::by_names(field(node, "name").map(|name| src.raw(name))),
            _ => Self::default(),
        }
    }

    pub fn by_declarations_in(root: Node<'_>, src: &Source) -> Self {
        named(root)
            .into_iter()
            .fold(Self::default(), |found, node| found | Self::by(node, src))
    }

    /// The names an expression list declares, such as a type switch's alias.
    pub fn by_list(list: Node<'_>, src: &Source) -> Self {
        Self::by_names(named(list).into_iter().map(|name| src.raw(name)))
    }

    pub fn by_signature(function: Node<'_>, src: &Source) -> Self {
        ["receiver", "type_parameters", "parameters", "result"]
            .iter()
            .filter_map(|name| field(function, name))
            .fold(Self::default(), |found, list| {
                found | Self::by_names(names_in(list, src))
            })
    }

    fn by_left(node: Node<'_>, src: &Source) -> Self {
        field(node, "left").map_or(Self::default(), |left| Self::by_list(left, src))
    }

    fn by_specs(declaration: Node<'_>, src: &Source) -> Self {
        specs(declaration)
            .into_iter()
            .fold(Self::default(), |found, spec| {
                let names = fields(spec, "name");
                found | Self::by_names(names.into_iter().map(|name| src.raw(name)))
            })
    }
}

/// The specs of a `var`, `const` or `type` declaration, grouped in parentheses or not.
pub fn specs(declaration: Node<'_>) -> Vec<Node<'_>> {
    named(declaration)
        .into_iter()
        .flat_map(|child| match child.kind() {
            kind if kind.ends_with("_spec_list") => named(child),
            _ => vec![child],
        })
        .filter(|child| child.kind().ends_with("_spec") || child.kind() == "type_alias")
        .collect()
}

/// The names declared in a parameter list.
pub fn names_in<'s>(list: Node<'_>, src: &'s Source) -> Vec<&'s str> {
    named(list)
        .into_iter()
        .flat_map(|parameter| fields(parameter, "name"))
        .map(|name| src.raw(name))
        .collect()
}

/// The statements of a `block`, `case` or `default` clause.
pub fn statements(parent: Node<'_>) -> Vec<Node<'_>> {
    child_of_kind(parent, "statement_list")
        .map(named)
        .unwrap_or_default()
}

/// Whether a loop condition is literally `true` (optionally parenthesized).
pub fn is_always_true(mut node: Node<'_>) -> bool {
    while node.kind() == "parenthesized_expression" {
        match only(&named(node)) {
            Some(inner) => node = inner,
            None => return false,
        }
    }
    node.kind() == "true"
}

pub fn is_panic_call(expression: Node<'_>, src: &Source) -> bool {
    expression.kind() == "call_expression"
        && field(expression, "function")
            .is_some_and(|f| f.kind() == "identifier" && src.raw(f) == "panic")
}

/// The label that a `break` or `continue` names, if any.
pub fn label_target(node: Node<'_>, src: &Source) -> Option<String> {
    child_of_kind(node, "label_name").map(|label| src.raw(label).to_owned())
}

/// The statement that a label is on, or `None` for a label at the end of a block.
pub fn labeled_inner(node: Node<'_>) -> Option<Node<'_>> {
    children(node)
        .into_iter()
        .find(|c| c.is_named() && !matches!(c.kind(), "label_name" | "comment"))
}

/// The statement below any labels, or `None` for labels at the end of a block.
fn unlabeled(node: Node<'_>) -> Option<Node<'_>> {
    let mut node = node;
    while node.kind() == "labeled_statement" {
        node = labeled_inner(node)?;
    }
    Some(node)
}
