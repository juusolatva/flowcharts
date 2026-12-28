//! Command-line interface: `flowcharts PATH [PATH ...] [options]`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, ValueEnum};

use crate::frontends::ParseResult;
use crate::inputs::{Exclude, Input, collision_error, expand};
use crate::ir::ChartOptions;
use crate::output::Writer;
use crate::pipeline::parse_all;
use crate::selection::select;
use crate::text::{path_text, report};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Format {
    Json,
}

/// Generate a control-flow flowchart for every function in Python and Go files.
#[derive(Debug, Parser)]
#[command(
    name = "flowcharts",
    version,
    after_help = "Put input paths before options that take several values \
                  (-f, --function, --exclude)."
)]
struct Args {
    /// Source files or directories
    #[arg(required = true, value_name = "PATH")]
    paths: Vec<PathBuf>,

    /// Output directory
    #[arg(short, long, value_name = "OUTDIR", default_value = "flowcharts")]
    output: PathBuf,

    /// Output formats
    #[arg(short, long, value_name = "FORMAT", num_args = 1.., default_value = "json")]
    format: Vec<Format>,

    /// Only chart these functions (e.g. 'load' or 'Inventory.find'); repeatable
    #[arg(long, value_name = "QUALNAME", num_args = 1..)]
    function: Vec<String>,

    /// Show plain variable assignments
    #[arg(long)]
    variables: bool,

    /// Hide parameters in the start node
    #[arg(long)]
    no_parameters: bool,

    /// Hide returned values in return nodes
    #[arg(long)]
    no_returns: bool,

    /// Never chart module-level code
    #[arg(long)]
    no_module: bool,

    /// Skip matching files and directories when walking a directory; a pattern without '/'
    /// matches names, one with '/' the relative path, and a trailing '/' matches directories
    /// only; repeatable
    #[arg(long, value_name = "GLOB", num_args = 1..)]
    exclude: Vec<Exclude>,

    /// Truncate node labels to N characters
    #[arg(long, value_name = "N", default_value = "60", value_parser = positive)]
    max_label: usize,
}

fn positive(text: &str) -> Result<usize, String> {
    match text.parse() {
        Ok(value) if value > 0 => Ok(value),
        _ => Err("must be a positive integer".into()),
    }
}

/// Run the command line of this process.
pub fn main() -> ExitCode {
    if run(&Args::parse()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

impl Args {
    fn chart_options(&self) -> ChartOptions {
        ChartOptions {
            show_variables: self.variables,
            show_parameters: !self.no_parameters,
            show_returns: !self.no_returns,
            max_label_length: self.max_label,
            show_module: !self.no_module,
        }
    }
}

/// Whether everything was charted and written.
fn run(args: &Args) -> bool {
    let expansion = expand(&args.paths, &args.exclude);
    if let Some(collision) = collision_error(&expansion.inputs, &[]) {
        report(&collision);
        return false;
    }
    report_all(expansion.warnings.iter().chain(&expansion.errors));
    let parsed = parse_all(expansion.inputs, &args.chart_options());
    report_all(&parsed.errors);
    let mut results = parsed.results;
    // Decided on the full result, so a file that only lacks the requested functions is quiet.
    let empty: Vec<bool> = results
        .iter()
        .map(|(input, result)| input.explicit && nothing_to_chart(result))
        .collect();
    if let Err(message) = select(&mut results, &args.function) {
        report(&message);
        return false;
    }
    for ((_, result), empty) in results.iter().zip(empty) {
        report_result(result, empty);
    }
    let written = write_all(&results, &args.output);
    let clean = results.iter().all(|(_, result)| result.warnings.is_empty());
    let unread = expansion.errors.len() + parsed.errors.len();
    unread == 0 && clean && written
}

/// Whether every document was written.
fn write_all(results: &[(Input, ParseResult)], outdir: &Path) -> bool {
    let mut writer = Writer::new(outdir);
    for (input, result) in results {
        writer.write(&result.document, &input.key);
    }
    !writer.write_failed
}

fn report_all<T: ToString>(messages: impl IntoIterator<Item = T>) {
    for message in messages {
        report(&message.to_string());
    }
}

fn report_result(result: &ParseResult, empty: bool) {
    report_all(&result.warnings);
    if empty {
        let path = path_text(&result.document.source);
        report(&format!("warning: {path}: nothing to chart"));
    }
}

fn nothing_to_chart(result: &ParseResult) -> bool {
    result.document.charts().next().is_none() && result.warnings.is_empty()
}
