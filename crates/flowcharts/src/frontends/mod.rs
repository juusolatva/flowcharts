//! Language frontends: turn a source file into an IR [`Document`].
//!
//! To add a language, implement [`Frontend`] and add an instance to [`FRONTENDS`].

pub mod go;
pub mod python;
mod source;
mod syntax;

use std::fmt;
use std::path::{Path, PathBuf};

use crate::cfg::builder::ChartError;
use crate::ir::{ChartOptions, Document, FunctionChart};
use crate::text::{display, path_text};

pub static FRONTENDS: [&dyn Frontend; 2] = [&python::PythonFrontend, &go::GoFrontend];

/// How deeply statements may nest before a function is skipped. Conversion and chart building
/// recurse, so this bounds their stack; [`crate::pipeline`] runs them with enough of it.
const MAX_NESTING: usize = 1000;

/// How many candidates a call through imports gets; the first ones, which are tried first, are
/// kept. One import can give every call through it a candidate per path segment, so without
/// limits a small crafted file would need gigabytes. Real code stays far below this and
/// [`MAX_NAME`].
const MAX_CANDIDATES: usize = 32;

/// How many characters an imported path, or the attributes called on an import, may have for
/// the call to be resolved.
const MAX_NAME: usize = 256;

fn is_overlong(name: &str) -> bool {
    name.chars().count() > MAX_NAME
}

pub trait Frontend: Sync {
    fn language(&self) -> &'static str;

    /// Lower-case file extensions, without the dot.
    fn extensions(&self) -> &'static [&'static str];

    fn parse(
        &self,
        file: &SourceFile<'_>,
        options: &ChartOptions,
    ) -> Result<ParseResult, SourceError>;
}

/// A file to parse.
#[derive(Clone, Copy, Debug)]
pub struct SourceFile<'a> {
    pub bytes: &'a [u8],
    pub path: &'a Path,
    /// Its output key (`pkg/io/load`), from which the module name is derived.
    pub key: &'a Path,
}

#[derive(Clone, Debug)]
pub struct ParseResult {
    pub document: Document,
    pub warnings: Vec<Diagnostic>,
    /// The decoded text the frontend charted, so nothing else decodes bytes.
    pub source_text: String,
}

/// A source file could not be read or parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError {
    pub path: PathBuf,
    pub message: String,
}

impl SourceError {
    pub fn new(path: &Path, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: error: {}", path_text(&self.path), self.message)
    }
}

impl std::error::Error for SourceError {}

/// A problem that did not stop the file from being charted (e.g. a skipped function).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub path: PathBuf,
    pub line: usize,
    pub message: String,
    /// The skipped chart, or `None` for an error outside functions.
    pub qualname: Option<String>,
}

impl Diagnostic {
    fn outside(path: &Path, line: usize) -> Self {
        Self {
            path: path.into(),
            line,
            message: "syntax error outside functions; nearby code may be missing".into(),
            qualname: None,
        }
    }

    fn syntax_error(path: &Path, line: usize, qualname: &str) -> Self {
        Self {
            path: path.into(),
            line,
            message: format!("syntax error in '{qualname}'; function skipped"),
            qualname: Some(qualname.into()),
        }
    }

    /// The warning for a function starting on `line` that could not be charted.
    fn skipped(path: &Path, line: usize, qualname: &str, error: ChartError) -> Self {
        let problem = match error {
            ChartError::StrayTransfer { loc, .. } => {
                return Self::syntax_error(path, loc.line, qualname);
            }
            ChartError::TooLarge { .. } => format!("is too large to chart ({error})"),
            ChartError::TooDeep => "is too deeply nested to chart".into(),
        };
        Self {
            path: path.into(),
            line,
            message: format!("'{qualname}' {problem}; function skipped"),
            qualname: Some(qualname.into()),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { line, message, .. } = self;
        write!(f, "{}:{line}: warning: {message}", path_text(&self.path))
    }
}

/// The charts of a file's functions so far, and the warnings about the others.
#[derive(Default)]
struct Charted {
    functions: Vec<FunctionChart>,
    warnings: Vec<Diagnostic>,
}

impl Charted {
    fn add(&mut self, result: Result<FunctionChart, Diagnostic>) {
        match result {
            Ok(function) => self.functions.push(function),
            Err(warning) => self.warnings.push(warning),
        }
    }

    /// The warnings by line, after the one about the code outside functions.
    fn sorted_warnings(&mut self, outside: Option<Diagnostic>) -> Vec<Diagnostic> {
        let mut warnings = std::mem::take(&mut self.warnings);
        warnings.sort_by_key(|warning| warning.line);
        outside.into_iter().chain(warnings).collect()
    }
}

/// The frontend for a file's extension, compared without regard to case.
pub fn frontend_for_path(path: &Path) -> Result<&'static dyn Frontend, SourceError> {
    let extension = path.extension().map(path_extension);
    FRONTENDS
        .into_iter()
        .find(|f| {
            extension
                .as_deref()
                .is_some_and(|e| f.extensions().contains(&e.to_lowercase().as_str()))
        })
        .ok_or_else(|| {
            let shown =
                extension.map_or("(no extension)".into(), |e| format!("'.{}'", display(&e)));
            SourceError::new(path, format!("unsupported file type {shown}"))
        })
}

fn path_extension(extension: &std::ffi::OsStr) -> String {
    crate::text::os_text(extension)
}
