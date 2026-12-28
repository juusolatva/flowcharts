//! Language-neutral intermediate representation of flowcharts.
//!
//! This is the contract between frontends (source parsers) and backends (renderers), and it is
//! exactly what the JSON output contains. It deliberately holds no layout data.

use std::path::PathBuf;

use serde::Serialize;

pub const SCHEMA_VERSION: u32 = 3;

/// Qualname of a file's module-level chart. No function qualname can equal it.
pub const MODULE_QUALNAME: &str = "<module>";

/// Edge label of every exception path; backends draw it dashed.
pub const EXCEPTION_LABEL: &str = "exception";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Start,
    End,
    Process,
    Decision,
    Loop,
    Return,
    Raise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    PositionalOnly,
    PositionalOrKeyword,
    VarPositional,
    KeywordOnly,
    VarKeyword,
}

/// Lines start at 1; columns are UTF-8 byte offsets starting at 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct SourceLocation {
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    pub label: String,
    pub location: Option<SourceLocation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Edge {
    pub source: String,
    pub target: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Parameter {
    pub name: String,
    pub annotation: Option<String>,
    pub default: Option<String>,
    pub kind: ParamKind,
}

/// A chart that a call may reach: its module name and its qualname in that module.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct CallRef {
    pub module: String,
    pub qualname: String,
}

impl CallRef {
    pub fn new(module: impl Into<String>, qualname: impl Into<String>) -> Self {
        Self {
            module: module.into(),
            qualname: qualname.into(),
        }
    }
}

/// A call written in a chart node. `candidates` lists where it may go, most likely first;
/// `target` is the first candidate charted in the run, set by the linker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Call {
    pub node: String,
    pub text: String,
    pub candidates: Vec<CallRef>,
    pub target: Option<CallRef>,
}

/// One flowchart: a function's or, with qualname [`MODULE_QUALNAME`], a module's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Chart {
    pub qualname: String,
    pub location: SourceLocation,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub calls: Vec<Call>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FunctionChart {
    #[serde(flatten)]
    pub chart: Chart,
    pub name: String,
    pub is_async: bool,
    pub parameters: Vec<Parameter>,
    pub returns: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Document {
    #[serde(serialize_with = "crate::serialize::path")]
    pub source: PathBuf,
    pub language: &'static str,
    pub functions: Vec<FunctionChart>,
    pub module_name: String,
    pub module: Option<Chart>,
    pub schema_version: u32,
}

impl Document {
    /// Every chart of the document: the functions, then the module chart.
    pub fn charts(&self) -> impl Iterator<Item = &Chart> {
        self.functions
            .iter()
            .map(|f| &f.chart)
            .chain(self.module.as_ref())
    }
}

/// Display options. They affect labels, which assignment nodes exist and whether a module chart
/// is built, never the data inside a chart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartOptions {
    pub show_variables: bool,
    pub show_parameters: bool,
    pub show_returns: bool,
    pub max_label_length: usize,
    pub show_module: bool,
}

impl Default for ChartOptions {
    fn default() -> Self {
        Self {
            show_variables: false,
            show_parameters: true,
            show_returns: true,
            max_label_length: 60,
            show_module: true,
        }
    }
}
