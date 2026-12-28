//! A function's signature: its label, its parameters and the names it declares.

use std::collections::HashSet;

use tree_sitter::Node;

use super::nodes::names_in;
use crate::frontends::source::Source;
use crate::frontends::syntax::{field, fields, named};
use crate::ir::{ChartOptions, ParamKind, Parameter};

/// Start-node signature label, respecting `show_parameters`.
pub fn signature_label(function: Node<'_>, src: &Source, options: &ChartOptions) -> String {
    let mut parts = vec!["func".to_owned()];
    parts.extend(field(function, "receiver").map(|receiver| src.label(receiver)));
    let name = src.field_label(function, "name") + &src.field_label(function, "type_parameters");
    if options.show_parameters {
        parts.push(name + &src.field_label(function, "parameters"));
        parts.extend(field(function, "result").map(|result| src.label(result)));
    } else {
        parts.push(name + "(...)");
    }
    parts.join(" ")
}

pub fn parameters(function: Node<'_>, src: &Source) -> Vec<Parameter> {
    let mut out = Vec::new();
    for node in field(function, "parameters").map(named).unwrap_or_default() {
        let kind = match node.kind() {
            "parameter_declaration" => ParamKind::PositionalOnly,
            "variadic_parameter_declaration" => ParamKind::VarPositional,
            _ => continue,
        };
        let annotation = field(node, "type").map(|t| src.label(t));
        let mut names: Vec<_> = fields(node, "name")
            .into_iter()
            .map(|n| src.raw(n))
            .collect();
        if names.is_empty() {
            names.push(""); // `func(int)`
        }
        out.extend(names.into_iter().map(|name| Parameter {
            name: name.to_owned(),
            annotation: annotation.clone(),
            default: None,
            kind,
        }));
    }
    out
}

/// Names that hide package and import names in the whole function: its parameters, named
/// results and type parameters (the receiver's included).
pub fn signature_names<'s>(function: Node<'_>, src: &'s Source) -> HashSet<&'s str> {
    let mut names: HashSet<_> = ["parameters", "result", "type_parameters"]
        .iter()
        .filter_map(|name| field(function, name))
        .flat_map(|list| names_in(list, src))
        .collect();
    // Below the receiver, collect the type names inside `[…]` only.
    let mut open: Vec<_> = field(function, "receiver")
        .map(|receiver| (receiver, false))
        .into_iter()
        .collect();
    while let Some((node, in_arguments)) = open.pop() {
        if in_arguments && node.kind() == "type_identifier" {
            names.insert(src.raw(node));
        }
        let inside = in_arguments || node.kind() == "type_arguments";
        open.extend(named(node).into_iter().map(|child| (child, inside)));
    }
    names
}
