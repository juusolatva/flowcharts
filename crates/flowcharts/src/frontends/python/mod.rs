//! Python frontend: parse a file with tree-sitter and build one chart per valid function.

mod calls;
mod decode;
mod imports;
mod module;
mod names;
mod nodes;
mod outline;
mod patterns;
mod signature;
mod statements;

use self::calls::Resolver;
use self::outline::{Function, Outline};
use self::statements::Converter;
use super::source::Source;
use super::syntax::line;
use super::{Charted, Diagnostic, Frontend, ParseResult, SourceError, SourceFile};
use crate::cfg::builder::build_chart;
use crate::cfg::model::Head;
use crate::ir::{ChartOptions, Document, FunctionChart, SCHEMA_VERSION};

pub struct PythonFrontend;

impl Frontend for PythonFrontend {
    fn language(&self) -> &'static str {
        "python"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["py"]
    }

    fn parse(
        &self,
        file: &SourceFile<'_>,
        options: &ChartOptions,
    ) -> Result<ParseResult, SourceError> {
        let path = file.path;
        let text = decode::decode(file.bytes, path)?;
        let src = Source::parse(
            text,
            path,
            &tree_sitter_python::LANGUAGE.into(),
            &["string"],
        )?;
        let outline = Outline::new(&src);
        let resolver = Resolver::new(&src, &outline, file.key);

        let mut charted = Charted::default();
        for index in 0..outline.functions.len() {
            charted.add(chart(index, &resolver, options));
        }
        let outside = outline.error_line(None);
        let module = if options.show_module && outside.is_none() {
            module::chart(&resolver, options).unwrap_or_else(|warning| {
                charted.warnings.push(warning);
                None
            })
        } else {
            None
        };
        let outside = outside.map(|line| Diagnostic::outside(path, line));
        Ok(ParseResult {
            warnings: charted.sorted_warnings(outside),
            document: Document {
                source: path.into(),
                language: self.language(),
                functions: charted.functions,
                module_name: resolver.into_module_name(),
                module,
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
        is_async,
        ..
    } = &resolver.outline.functions[index];
    if let Some(line) = resolver.outline.error_line(Some(index)) {
        return Err(Diagnostic::syntax_error(&src.path, line, qualname));
    }
    let label = signature::signature_label(*node, src, options);
    let start = Head::new(label, src.location(*node), Vec::new());
    let chart = Converter::new(resolver, Some(index), options)
        .body_of(*node)
        .and_then(|body| build_chart(qualname, &start, &body, options))
        .map_err(|error| Diagnostic::skipped(&src.path, line(*node), qualname, error))?;
    Ok(FunctionChart {
        chart,
        name: name.clone(),
        is_async: *is_async,
        parameters: signature::parameters(*node, src),
        returns: node
            .child_by_field_name("return_type")
            .map(|returns| src.label(returns)),
    })
}
