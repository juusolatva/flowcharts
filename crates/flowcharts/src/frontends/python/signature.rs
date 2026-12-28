//! A function's signature: its label and its parameters.

use tree_sitter::Node;

use super::outline::identifier;
use crate::frontends::source::Source;
use crate::frontends::syntax::{child_of_kind, field, named};
use crate::ir::{ChartOptions, ParamKind, Parameter};

/// `"async "` for an `async def`/`for`/`with`, else nothing.
pub fn async_prefix(node: Node<'_>) -> &'static str {
    match child_of_kind(node, "async") {
        Some(_) => "async ",
        None => "",
    }
}

pub fn signature_label(function: Node<'_>, src: &Source, options: &ChartOptions) -> String {
    let prefix = async_prefix(function);
    let name = src.field_label(function, "name");
    if !options.show_parameters {
        return format!("{prefix}def {name}(...)");
    }
    let parameters = src.field_label(function, "parameters");
    let mut label = format!("{prefix}def {name}{parameters}");
    if let Some(returns) = field(function, "return_type") {
        label = format!("{label} -> {}", src.label(returns));
    }
    label
}

pub fn parameters(function: Node<'_>, src: &Source) -> Vec<Parameter> {
    let mut out: Vec<Parameter> = Vec::new();
    let mut kind = ParamKind::PositionalOrKeyword;
    let nodes = field(function, "parameters").map(named).unwrap_or_default();
    for node in nodes {
        match node.kind() {
            "positional_separator" => {
                for parameter in &mut out {
                    parameter.kind = ParamKind::PositionalOnly;
                }
            }
            "keyword_separator" => kind = ParamKind::KeywordOnly,
            "identifier"
            | "list_splat_pattern"
            | "dictionary_splat_pattern"
            | "typed_parameter"
            | "default_parameter"
            | "typed_default_parameter" => {
                let parameter = parameter(node, kind, src);
                if parameter.kind == ParamKind::VarPositional {
                    kind = ParamKind::KeywordOnly;
                }
                out.push(parameter);
            }
            _ => {}
        }
    }
    out
}

fn parameter(node: Node<'_>, kind: ParamKind, src: &Source) -> Parameter {
    // `*args: int` holds the splat as its first child.
    let target = match node.kind() {
        "typed_parameter" => node.child(0).unwrap_or(node),
        _ => node,
    };
    let text = |name| field(node, name).map(|child| src.label(child));
    Parameter {
        name: parameter_name(node, src),
        annotation: text("type"),
        default: text("value"),
        kind: match target.kind() {
            "list_splat_pattern" => ParamKind::VarPositional,
            "dictionary_splat_pattern" => ParamKind::VarKeyword,
            _ => kind,
        },
    }
}

/// `x`, `x=1`, `x: T`, `x: T = 1`, `*x`, `**x` and `*x: T` give `x`; separators give nothing.
pub fn parameter_name(parameter: Node<'_>, src: &Source) -> String {
    let mut node = parameter;
    loop {
        if node.kind() == "identifier" {
            return identifier(node, src).into_owned();
        }
        let inner = field(node, "name").or_else(|| {
            named(node).into_iter().find(|child| {
                matches!(
                    child.kind(),
                    "identifier" | "list_splat_pattern" | "dictionary_splat_pattern"
                )
            })
        });
        match inner {
            Some(inner) => node = inner,
            None => return String::new(),
        }
    }
}
