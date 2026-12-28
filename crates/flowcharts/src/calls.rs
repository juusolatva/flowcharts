//! Link calls to the charts of a run: each call's target is its first candidate charted.

use std::collections::{BTreeSet, HashMap};

use crate::ir::{CallRef, Chart, Document};

/// A chart in the run: its document's index and its qualname.
pub type ChartKey = (usize, String);

/// The document of each unique `(module_name, qualname)` pair. Empty module names and pairs
/// shared by several charts are left out, so linking never depends on document order.
fn unique_targets(documents: &[Document]) -> HashMap<CallRef, usize> {
    let mut found: HashMap<CallRef, Option<usize>> = HashMap::new();
    for (i, doc) in documents.iter().enumerate() {
        if doc.module_name.is_empty() {
            continue;
        }
        for function in &doc.functions {
            let key = CallRef::new(&doc.module_name, &function.chart.qualname);
            found
                .entry(key)
                .and_modify(|seen| *seen = None)
                .or_insert(Some(i));
        }
    }
    found
        .into_iter()
        .filter_map(|(key, doc)| Some((key, doc?)))
        .collect()
}

/// Set every call's `target` to its first candidate among the run's function charts, or
/// `None`. Module charts are never targets.
pub fn link(documents: &mut [Document]) {
    let index = unique_targets(documents);
    for doc in documents {
        let functions = doc.functions.iter_mut().map(|f| &mut f.chart);
        for chart in functions.chain(doc.module.as_mut()) {
            for call in &mut chart.calls {
                call.target = call
                    .candidates
                    .iter()
                    .find(|r| index.contains_key(r))
                    .cloned();
            }
        }
    }
}

/// Sorted, deduplicated caller → callee pairs for the calls that have a target. Module charts
/// can be callers.
pub fn resolved_edges(documents: &[Document]) -> Vec<(ChartKey, ChartKey)> {
    let drawn = unique_targets(documents);
    let callee = |target: &CallRef| Some((*drawn.get(target)?, target.qualname.clone()));
    let edges_from = |caller: usize, chart: &Chart| -> Vec<_> {
        let targets = chart.calls.iter().filter_map(|call| call.target.as_ref());
        targets
            .filter_map(callee)
            .map(|callee| ((caller, chart.qualname.clone()), callee))
            .collect()
    };
    let charts = documents
        .iter()
        .enumerate()
        .flat_map(|(i, doc)| doc.charts().map(move |chart| (i, chart)));
    let edges: BTreeSet<_> = charts.flat_map(|(i, chart)| edges_from(i, chart)).collect();
    edges.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Call, FunctionChart, SCHEMA_VERSION, SourceLocation};

    fn chart(qualname: &str, candidates: &[&str]) -> Chart {
        let location = SourceLocation {
            line: 1,
            column: 0,
            end_line: 1,
            end_column: 1,
        };
        let calls = candidates.iter().map(|text| Call {
            node: "n".into(),
            text: (*text).into(),
            candidates: text
                .split(' ')
                .filter_map(|r| r.split_once(':'))
                .map(|(module, qualname)| CallRef::new(module, qualname))
                .collect(),
            target: None,
        });
        Chart {
            qualname: qualname.into(),
            location,
            nodes: vec![],
            edges: vec![],
            calls: calls.collect(),
        }
    }

    /// A document with functions given as `(qualname, calls)`; a call is its candidates,
    /// written `module:qualname` with spaces between.
    fn document(module: &str, functions: &[(&str, &[&str])]) -> Document {
        let functions = functions.iter().map(|(name, calls)| FunctionChart {
            chart: chart(name, calls),
            name: (*name).into(),
            is_async: false,
            parameters: vec![],
            returns: None,
        });
        Document {
            source: "x".into(),
            language: "python",
            functions: functions.collect(),
            module_name: module.into(),
            module: None,
            schema_version: SCHEMA_VERSION,
        }
    }

    fn targets(doc: &Document) -> Vec<String> {
        doc.charts()
            .flat_map(|chart| &chart.calls)
            .map(|call| match &call.target {
                Some(target) => format!("{}:{}", target.module, target.qualname),
                None => "-".into(),
            })
            .collect()
    }

    #[test]
    fn the_first_charted_candidate_is_the_target() {
        let mut run = [
            document("app", &[("f", &["p.x:g p:x.g", "p.y:g p:y.g", "q:h"])]),
            document("p", &[("x.g", &[]), ("y.g", &[])]),
            document("p.x", &[("g", &[])]),
        ];
        link(&mut run);
        assert_eq!(targets(&run[0]), ["p.x:g", "p:y.g", "-"]);
        let f = (0, "f".to_owned());
        let edges = [(f.clone(), (1, "y.g".into())), (f, (2, "g".into()))];
        assert_eq!(resolved_edges(&run), edges);
        run.reverse();
        link(&mut run);
        assert_eq!(targets(&run[2]), ["p.x:g", "p:y.g", "-"]);
    }

    #[test]
    fn names_shared_by_several_charts_are_left_unlinked() {
        let mut run = [
            document("app", &[("f", &["pkg:dup", "pkg:ok", ":h"])]),
            document("pkg", &[("dup", &[])]),
            document("pkg", &[("dup", &[]), ("ok", &[])]),
            document("", &[("h", &[])]),
        ];
        link(&mut run);
        assert_eq!(targets(&run[0]), ["-", "pkg:ok", "-"]);
    }

    #[test]
    fn module_charts_call_but_are_never_targets() {
        let mut app = document("app", &[("main", &["app:<module>"])]);
        app.module = Some(chart("<module>", &["app:main", "app:main"]));
        let mut run = [app];
        link(&mut run);
        assert_eq!(targets(&run[0]), ["-", "app:main", "app:main"]);
        let edge = ((0, "<module>".to_owned()), (0, "main".to_owned()));
        assert_eq!(resolved_edges(&run), [edge]);
    }
}
