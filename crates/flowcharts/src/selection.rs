//! `--function`: keep only the named charts of a run.
//!
//! `<module>` names module charts. Names match when they are Unicode-equivalent (NFKC), so a name
//! typed as the source spells it finds the chart even when the frontend normalized it.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;

use crate::frontends::ParseResult;
use crate::inputs::Input;
use crate::ir::MODULE_QUALNAME;

/// Keep only the charts in `names` and the warnings that concern them, or return the error about
/// unknown names. Skipped charts count as known. No names at all select everything.
pub fn select(results: &mut [(Input, ParseResult)], names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    check_known(results, names)?;
    let wanted: HashSet<String> = names.iter().map(|name| name_key(name)).collect();
    for (_, result) in results {
        keep(result, |name| wanted.contains(&name_key(name)));
    }
    Ok(())
}

fn keep(result: &mut ParseResult, is_wanted: impl Fn(&str) -> bool) {
    let document = &mut result.document;
    document.functions.retain(|f| is_wanted(&f.chart.qualname));
    document.module.take_if(|_| !is_wanted(MODULE_QUALNAME));
    result
        .warnings
        .retain(|w| w.qualname.as_deref().is_none_or(&is_wanted));
}

fn check_known(results: &[(Input, ParseResult)], names: &[String]) -> Result<(), String> {
    let charts: Vec<Name> = results.iter().flat_map(|(_, r)| charts(r)).collect();
    let known: HashSet<String> = charts
        .iter()
        .map(|chart| name_key(chart.qualname))
        .collect();
    let unknown = names.iter().filter(|name| !known.contains(&name_key(name)));
    let unknown = unique(unknown.map(|name| format!("'{name}'")));
    if unknown.is_empty() {
        return Ok(());
    }
    let mut available = unique(charts.iter().map(Name::shown)).join(", ");
    if available.is_empty() {
        available = "(none)".into();
    }
    let unknown = unknown.join(", ");
    Err(format!(
        "error: unknown function {unknown}; available: {available}"
    ))
}

/// The name of a chart that a file has, or would have.
struct Name<'r> {
    qualname: &'r str,
    skipped: bool,
}

impl Name<'_> {
    fn shown(&self) -> String {
        let note = if self.skipped { " (skipped)" } else { "" };
        format!("{}{note}", self.qualname)
    }
}

fn charts(result: &ParseResult) -> impl Iterator<Item = Name<'_>> {
    let charted = result.document.charts().map(|chart| Name {
        qualname: &chart.qualname,
        skipped: false,
    });
    let skipped = result.warnings.iter().filter_map(|w| w.qualname.as_deref());
    charted.chain(skipped.map(|qualname| Name {
        qualname,
        skipped: true,
    }))
}

/// `items` without repeats, in order.
fn unique(items: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items.filter(|item| seen.insert(item.clone())).collect()
}

fn name_key(name: &str) -> String {
    name.nfkc().collect()
}
