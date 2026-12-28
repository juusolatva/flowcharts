//! Go frontend: parse a file with tree-sitter-go and build one chart per valid function.

mod calls;
mod imports;
mod nodes;
mod outline;
mod signature;
mod statements;

use self::calls::Resolver;
use self::outline::{Function, Outline};
use self::statements::Converter;
use super::source::{Source, check_bytes, decode_utf8};
use super::syntax::line;
use super::{Charted, Diagnostic, Frontend, ParseResult, SourceError, SourceFile};
use crate::cfg::builder::build_chart;
use crate::cfg::model::Head;
use crate::ir::{ChartOptions, Document, FunctionChart, SCHEMA_VERSION};

const LITERALS: &[&str] = &[
    "interpreted_string_literal",
    "raw_string_literal",
    "rune_literal",
];

pub struct GoFrontend;

impl Frontend for GoFrontend {
    fn language(&self) -> &'static str {
        "go"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["go"]
    }

    fn parse(
        &self,
        file: &SourceFile<'_>,
        options: &ChartOptions,
    ) -> Result<ParseResult, SourceError> {
        let path = file.path;
        check_bytes(file.bytes, path)?;
        let text = decode_utf8(file.bytes, path)?;
        let src = Source::parse(text, path, &tree_sitter_go::LANGUAGE.into(), LITERALS)?;
        let outline = Outline::new(&src);
        let resolver = Resolver::new(&src, &outline, file.key);

        let mut charted = Charted::default();
        for index in 0..outline.functions.len() {
            charted.add(chart(index, &resolver, options));
        }
        let outside = outline.error_line(None);
        let outside = outside.map(|line| Diagnostic::outside(path, line));
        Ok(ParseResult {
            warnings: charted.sorted_warnings(outside),
            document: Document {
                source: path.into(),
                language: self.language(),
                functions: charted.functions,
                module_name: resolver.into_module_name(),
                module: None,
                schema_version: SCHEMA_VERSION,
            },
            source_text: src.text,
        })
    }
}

/// The chart of the function with this index, or the warning that it was skipped.
fn chart(
    index: usize,
    resolver: &Resolver<'_>,
    options: &ChartOptions,
) -> Result<FunctionChart, Diagnostic> {
    let src = resolver.src;
    let Function {
        node,
        qualname,
        name,
        ..
    } = &resolver.outline.functions[index];
    if let Some(line) = resolver.outline.error_line(Some(index)) {
        return Err(Diagnostic::syntax_error(&src.path, line, qualname));
    }
    let label = signature::signature_label(*node, src, options);
    let start = Head::new(label, src.location(*node), Vec::new());
    let chart = Converter::new(resolver, index, options)
        .body_of(*node)
        .and_then(|body| build_chart(qualname, &start, &body, options))
        .map_err(|error| Diagnostic::skipped(&src.path, line(*node), qualname, error))?;
    Ok(FunctionChart {
        chart,
        name: name.clone(),
        is_async: false,
        parameters: signature::parameters(*node, src),
        returns: node
            .child_by_field_name("result")
            .map(|result| src.label(result)),
    })
}
