//! Module-level code: decide whether a file's top level does work, and chart it if so.

use tree_sitter::Node;

use super::calls::Resolver;
use super::nodes::is_docstring;
use super::statements::Converter;
use crate::cfg::builder::{ChartError, build_chart};
use crate::cfg::model::Head;
use crate::frontends::Diagnostic;
use crate::frontends::source::Source;
use crate::frontends::syntax::{line, named, only};
use crate::ir::{Chart, ChartOptions, MODULE_QUALNAME, SourceLocation};
use crate::text::{display, os_text};

/// The module's top-level statements as a chart, `None` when they only import and define
/// things, or the warning when the chart had to be skipped.
pub fn chart(resolver: &Resolver<'_>, options: &ChartOptions) -> Result<Option<Chart>, Diagnostic> {
    let src = resolver.src;
    let root = src.tree.root_node();
    if !does_work(root, src) {
        return Ok(None);
    }
    build(root, resolver, options).map(Some).map_err(|error| {
        let (line, message) = match error {
            ChartError::StrayTransfer { loc, .. } => {
                (loc.line, "syntax error in module code".to_owned())
            }
            ChartError::TooLarge { .. } => (
                first_line(root),
                format!("module code is too large to chart ({error})"),
            ),
            ChartError::TooDeep => (
                first_line(root),
                "module code is too deeply nested to chart".to_owned(),
            ),
        };
        Diagnostic {
            path: src.path.clone(),
            line,
            message: format!("{message}; module chart skipped"),
            qualname: Some(MODULE_QUALNAME.into()),
        }
    })
}

fn build(
    root: Node<'_>,
    resolver: &Resolver<'_>,
    options: &ChartOptions,
) -> Result<Chart, ChartError> {
    let src = resolver.src;
    let location = location(root, src);
    let stem = os_text(src.path.file_stem().unwrap_or_default());
    let start = Head::new(format!("module {}", display(&stem)), location, Vec::new());
    let body = Converter::new(resolver, None, options).statements(root)?;
    build_chart(MODULE_QUALNAME, &start, &body, options)
}

/// Whether the top level has a statement other than a docstring, imports, definitions,
/// assignments, `pass`, `...` or `global` (library modules get no module chart).
fn does_work(root: Node<'_>, src: &Source) -> bool {
    let stmts = named(root);
    let docstring = stmts.first().is_some_and(|stmt| is_docstring(*stmt, src));
    stmts
        .into_iter()
        .skip(usize::from(docstring))
        .any(|stmt| !declares(stmt))
}

fn declares(stmt: Node<'_>) -> bool {
    match stmt.kind() {
        "import_statement"
        | "import_from_statement"
        | "future_import_statement"
        | "function_definition"
        | "decorated_definition"
        | "class_definition"
        | "type_alias_statement"
        | "pass_statement"
        | "global_statement" => true,
        "expression_statement" => only(&named(stmt)).is_some_and(|expression| {
            matches!(
                expression.kind(),
                "assignment" | "augmented_assignment" | "ellipsis"
            )
        }),
        _ => false,
    }
}

fn first_line(root: Node<'_>) -> usize {
    named(root).first().map_or(1, |stmt| line(*stmt))
}

/// From the first statement (leading comments such as a shebang excluded) to the last token.
fn location(root: Node<'_>, src: &Source) -> SourceLocation {
    let whole = src.location(root);
    match named(root).first() {
        Some(first) => SourceLocation {
            line: line(*first),
            column: first.start_position().column,
            ..whole
        },
        None => whole,
    }
}
