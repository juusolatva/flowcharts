//! Sources with the charts that they must give, one JSON file per language in `cases/`.
//!
//! The first cases came from the test suite of the Python engine in `src/flowcharts`, with
//! that engine's results. After an intended change, rewrite the expected results with
//! `UPDATE_CASES=1 cargo test --test cases` and review the diff.

#![allow(clippy::unwrap_used)] // in the helpers; clippy.toml covers the tests themselves

use std::path::{Path, PathBuf};

use flowcharts::frontends::{ParseResult, SourceFile, frontend_for_path};
use flowcharts::ir::{CallRef, Chart, ChartOptions, SourceLocation};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
struct Case {
    name: String,
    path: PathBuf,
    /// The output key; the file's stem when missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Options::is_default")]
    options: Options,
    /// Lines, without their `\n`.
    source: Vec<String>,
    expected: Vec<String>,
}

/// The chart options that differ from the defaults.
#[derive(Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Options {
    #[serde(skip_serializing_if = "Option::is_none")]
    show_variables: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    show_parameters: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    show_returns: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_label_length: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    show_module: Option<bool>,
}

impl Options {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn chart_options(&self) -> ChartOptions {
        let default = ChartOptions::default();
        ChartOptions {
            show_variables: self.show_variables.unwrap_or(default.show_variables),
            show_parameters: self.show_parameters.unwrap_or(default.show_parameters),
            show_returns: self.show_returns.unwrap_or(default.show_returns),
            max_label_length: self.max_label_length.unwrap_or(default.max_label_length),
            show_module: self.show_module.unwrap_or(default.show_module),
        }
    }
}

fn result_of(case: &Case) -> Vec<String> {
    let stem = Path::new(case.path.file_stem().unwrap());
    let source = case.source.join("\n");
    let file = SourceFile {
        bytes: source.as_bytes(),
        path: &case.path,
        key: case.key.as_deref().unwrap_or(stem),
    };
    let frontend = frontend_for_path(&case.path).unwrap();
    let result = frontend.parse(&file, &case.options.chart_options());
    match result {
        Ok(result) => {
            check_integrity(&case.name, &result);
            render(&result)
        }
        Err(error) => vec![error.to_string()],
    }
}

/// What every chart must satisfy: unique IDs, no `:` in them (DOT reads it as a port), and
/// edges and calls between real nodes.
fn check_integrity(name: &str, result: &ParseResult) {
    for chart in result.document.charts() {
        let mut ids: Vec<_> = chart.nodes.iter().map(|n| n.id.as_str()).collect();
        ids.sort_unstable();
        assert!(ids.windows(2).all(|w| w[0] != w[1]), "{name}: duplicate ID");
        assert!(!ids.iter().any(|id| id.contains(':')), "{name}: ':' in ID");
        let known = |id: &str| ids.binary_search(&id).is_ok();
        let edges = chart.edges.iter();
        assert!(
            edges.clone().all(|e| known(&e.source) && known(&e.target)),
            "{name}: edges"
        );
        assert!(chart.calls.iter().all(|c| known(&c.node)), "{name}: calls");
    }
}

fn render(result: &ParseResult) -> Vec<String> {
    let doc = &result.document;
    let mut out = vec![format!("module name: {}", doc.module_name)];
    for function in &doc.functions {
        let kind = if function.is_async {
            "async function"
        } else {
            "function"
        };
        let chart = &function.chart;
        let location = location(Some(chart.location));
        out.push(format!(
            "{kind} {} ({}) {location}",
            chart.qualname, function.name
        ));
        for p in &function.parameters {
            let annotation = p.annotation.as_ref().map(|a| format!(": {a}"));
            let default = p.default.as_ref().map(|d| format!(" = {d}"));
            out.push(format!(
                "  parameter {} {}{}{}",
                json(p.kind).trim_matches('"'),
                p.name,
                annotation.unwrap_or_default(),
                default.unwrap_or_default()
            ));
        }
        out.extend(function.returns.iter().map(|r| format!("  returns {r}")));
        render_graph(chart, &mut out);
    }
    if let Some(module) = &doc.module {
        out.push(format!("module chart {}", location(Some(module.location))));
        render_graph(module, &mut out);
    }
    out.extend(result.warnings.iter().map(ToString::to_string));
    out
}

fn render_graph(chart: &Chart, out: &mut Vec<String>) {
    out.extend(chart.nodes.iter().map(|n| {
        let kind = json(n.kind);
        let (kind, location) = (kind.trim_matches('"'), location(n.location));
        format!("  {kind} {} {location} {}", n.id, json(&n.label))
    }));
    out.extend(chart.edges.iter().map(|e| {
        let label = e.label.as_ref().map(|label| format!(" [{label}]"));
        format!(
            "  {} -> {}{}",
            e.source,
            e.target,
            label.unwrap_or_default()
        )
    }));
    out.extend(chart.calls.iter().map(|call| {
        let refs = call.candidates.iter();
        let refs: String = refs
            .map(|CallRef { module, qualname }| format!(" {module}|{qualname}"))
            .collect();
        format!("  call {} {}{refs}", call.node, json(&call.text))
    }));
}

fn location(location: Option<SourceLocation>) -> String {
    location.map_or("-".into(), |l| {
        format!("{}:{}-{}:{}", l.line, l.column, l.end_line, l.end_column)
    })
}

fn json(value: impl Serialize) -> String {
    serde_json::to_string(&value).unwrap()
}

fn check(language: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/cases/{language}.json"));
    let mut cases: Vec<Case> =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(!cases.is_empty());
    let mut failed = Vec::new();
    for case in &mut cases {
        let result = result_of(case);
        if result != case.expected {
            let difference = difference(&case.expected, &result);
            failed.push(format!("{}:\n{difference}", case.name));
            case.expected = result;
        }
    }
    if std::env::var_os("UPDATE_CASES").is_some() {
        let mut text = Vec::new();
        let indent = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut serializer = serde_json::Serializer::with_formatter(&mut text, indent);
        cases.serialize(&mut serializer).unwrap();
        text.push(b'\n');
        std::fs::write(&path, text).unwrap();
        return;
    }
    let count = failed.len();
    assert!(
        failed.is_empty(),
        "{count} cases differ\n{}",
        failed.join("\n")
    );
}

fn difference(expected: &[String], result: &[String]) -> String {
    let missing = expected.iter().filter(|line| !result.contains(line));
    let added = result.iter().filter(|line| !expected.contains(line));
    missing
        .map(|line| format!("  - {line}\n"))
        .chain(added.map(|line| format!("  + {line}\n")))
        .collect()
}

#[test]
fn python_cases() {
    check("python");
}

#[test]
fn go_cases() {
    check("go");
}
