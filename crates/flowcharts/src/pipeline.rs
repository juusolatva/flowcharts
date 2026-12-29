//! Parse the inputs of a run and link their calls. It prints nothing.

use std::fs::File;
use std::io::{self, Read as _};
use std::num::NonZero;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::calls::link;
use crate::frontends::{ParseResult, SourceError, SourceFile, frontend_for_path};
use crate::inputs::{Input, reason};
use crate::ir::ChartOptions;

/// Enough for the frontends' nesting limit, in debug builds too. Only what is used is
/// allocated.
const STACK_SIZE: usize = 256 << 20;

/// The largest source file that is read. Parsing takes many times a file's size in memory, so a
/// crafted file could exhaust it.
const MAX_SOURCE_BYTES: u64 = 8 << 20;

#[derive(Debug, Default)]
pub struct Parsed {
    /// Every file that could be read, in input order, with linked calls.
    pub results: Vec<(Input, ParseResult)>,
    /// The other files, in input order.
    pub errors: Vec<SourceError>,
}

/// Parse every input and link the calls across the run. The result does not depend on how the
/// files are spread over threads.
pub fn parse_all(inputs: Vec<Input>, options: &ChartOptions) -> Parsed {
    let parsed = parse_in_parallel(&inputs, options);
    let mut out = Parsed::default();
    let mut documents = Vec::new();
    let mut rest = Vec::new();
    for (input, result) in inputs.into_iter().zip(parsed) {
        match result {
            Ok(result) => {
                documents.push(result.document);
                rest.push((input, result.warnings, result.source_text));
            }
            Err(error) => out.errors.push(error),
        }
    }
    link(&mut documents);
    out.results = documents
        .into_iter()
        .zip(rest)
        .map(|(document, (input, warnings, source_text))| {
            let result = ParseResult {
                document,
                warnings,
                source_text,
            };
            (input, result)
        })
        .collect();
    out
}

fn parse_in_parallel(
    inputs: &[Input],
    options: &ChartOptions,
) -> Vec<Result<ParseResult, SourceError>> {
    let threads = thread::available_parallelism()
        .map_or(1, NonZero::get)
        .min(inputs.len());
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some((index, input)) = {
            let index = next.fetch_add(1, Ordering::Relaxed);
            inputs.get(index).map(|input| (index, input))
        } {
            done.push((index, parse_file(input, options)));
        }
        done
    };
    let mut results = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .filter_map(|_| {
                let builder = thread::Builder::new().stack_size(STACK_SIZE);
                builder.spawn_scoped(scope, work).ok()
            })
            .collect();
        let mut results = Vec::with_capacity(inputs.len());
        for worker in workers {
            match worker.join() {
                Ok(done) => results.extend(done),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        results
    });
    results.extend(work()); // anything left if no thread could be started
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

fn parse_file(input: &Input, options: &ChartOptions) -> Result<ParseResult, SourceError> {
    let frontend = frontend_for_path(&input.path)?;
    let source = read_limited(&input.path).map_err(|err| {
        let message = match err.kind() {
            io::ErrorKind::NotFound => "no such file".into(),
            _ => reason(&err),
        };
        SourceError::new(&input.path, message)
    })?;
    if source.len() as u64 > MAX_SOURCE_BYTES {
        let message = format!("file is larger than {} MiB", MAX_SOURCE_BYTES >> 20);
        return Err(SourceError::new(&input.path, message));
    }
    let file = SourceFile {
        bytes: &source,
        path: &input.path,
        key: &input.key,
    };
    frontend.parse(&file, options)
}

/// Read a file, or one byte more than the limit of a larger one. Its size is not asked for
/// first: a device has none.
fn read_limited(path: &Path) -> io::Result<Vec<u8>> {
    let mut source = Vec::new();
    let file = File::open(path)?;
    file.take(MAX_SOURCE_BYTES + 1).read_to_end(&mut source)?;
    Ok(source)
}
