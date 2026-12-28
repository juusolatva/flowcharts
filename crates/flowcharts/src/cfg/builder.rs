//! Build a function's flowchart (nodes and edges) from model statements.
//!
//! The builder threads a *frontier* through the statements: the pending `(node, edge label)`
//! pairs whose outgoing edge should point at the next node. A statement that ends the path
//! (`Return`, `Raise`, `Break`, `Continue`, `Fallthrough`) returns an empty frontier.

use std::fmt;
use std::rc::Rc;

use super::finally::{FinallyContext, Scope};
use super::model::{Arm, Block, Branch, Head, Loop, Stmt};
use super::transfers::{BreakTarget, FallthroughContext, LoopContext};
use crate::ir::{Call, Chart, ChartOptions, Edge, Node, NodeKind, SourceLocation};
use crate::labels::shorten;

pub(super) type Id = Rc<str>;
pub(super) type Frontier = Vec<(Id, Option<Rc<str>>)>;
type Result<T> = std::result::Result<T, ChartError>;

// Each `finally` body is copied for every way out of its `try`, so nesting cleanup inside
// cleanup multiplies the chart. Real code stays far below these (the largest function in a
// typical site-packages has a few hundred nodes); a crafted file is cut off before it can
// exhaust memory.
pub const MAX_NODES: usize = 10_000;
pub const MAX_EDGES: usize = 4 * MAX_NODES;

/// Why a function has no chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartError {
    /// A `break`/`continue`/`fallthrough` with nowhere to go (a syntax error the frontend
    /// reports).
    StrayTransfer {
        kind: &'static str,
        loc: SourceLocation,
    },
    /// The chart would exceed [`MAX_NODES`] or [`MAX_EDGES`].
    TooLarge { limit: usize, what: &'static str },
    /// The statements are nested deeper than the frontend converts.
    TooDeep,
}

impl fmt::Display for ChartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StrayTransfer { kind, loc } => write!(f, "stray {kind} on line {}", loc.line),
            Self::TooLarge { limit, what } => write!(f, "more than {limit} {what}"),
            Self::TooDeep => write!(f, "too deeply nested"),
        }
    }
}

impl std::error::Error for ChartError {}

/// Chart `body` after a start node made from `start`, whose location is the chart's.
pub fn build_chart(
    qualname: &str,
    start: &Head,
    body: &Block,
    options: &ChartOptions,
) -> Result<Chart> {
    let mut builder = ChartBuilder::new(qualname, start.loc, options);
    let start_id: Id = format!("{qualname}#start").into();
    let end = builder.end.clone();
    let start_label = builder.label(&start.label);
    builder.chart.nodes.push(Node {
        id: start_id.to_string(),
        kind: NodeKind::Start,
        label: start_label,
        location: Some(start.loc),
    });
    builder.chart.nodes.push(Node {
        id: end.to_string(),
        kind: NodeKind::End,
        label: "end".into(),
        location: None,
    });
    let last = builder.block(body, vec![(start_id, None)])?;
    builder.connect(last, &end)?;
    Ok(builder.chart)
}

pub(super) struct ChartBuilder<'a> {
    options: &'a ChartOptions,
    pub(super) chart: Chart,
    end: Id,
    pub(super) break_targets: Vec<BreakTarget>,
    pub(super) loops: Vec<LoopContext>,
    pub(super) fallthroughs: Vec<FallthroughContext>,
    pub(super) pending: Vec<FinallyContext>,
    /// Innermost last; nodes raise into the last one.
    pub(super) scopes: Vec<Scope>,
    pub(super) copy_suffix: String,
    /// Show hidden steps, because the block has nothing else.
    reveal: bool,
}

impl<'a> ChartBuilder<'a> {
    fn new(qualname: &str, location: SourceLocation, options: &'a ChartOptions) -> Self {
        Self {
            options,
            chart: Chart {
                qualname: qualname.into(),
                location,
                nodes: Vec::new(),
                edges: Vec::new(),
                calls: Vec::new(),
            },
            end: format!("{qualname}#end").into(),
            break_targets: Vec::new(),
            loops: Vec::new(),
            fallthroughs: Vec::new(),
            pending: Vec::new(),
            scopes: Vec::new(),
            copy_suffix: String::new(),
            reveal: false,
        }
    }

    // -- statements ---------------------------------------------------------

    pub(super) fn block(&mut self, stmts: &Block, mut frontier: Frontier) -> Result<Frontier> {
        // A block made only of hidden steps would look empty (e.g. an `if` whose True and
        // False edges meet at the same node), so it shows them anyway.
        let reveal = !stmts.iter().any(|stmt| self.visible(stmt));
        let saved = std::mem::replace(&mut self.reveal, reveal);
        for stmt in stmts {
            frontier = self.stmt(stmt, frontier)?;
        }
        self.reveal = saved;
        Ok(frontier)
    }

    /// Whether the statement gets a node under the normal (non-reveal) rules.
    fn visible(&self, stmt: &Stmt) -> bool {
        self.options.show_variables || !matches!(stmt, Stmt::Step(step) if step.hidden)
    }

    fn stmt(&mut self, stmt: &Stmt, frontier: Frontier) -> Result<Frontier> {
        match stmt {
            Stmt::Step(_) if !self.reveal && !self.visible(stmt) => Ok(frontier),
            Stmt::Step(step) => {
                let id = self.add_node(NodeKind::Process, &step.head, frontier)?;
                self.block(&step.body, vec![(id, None)])
            }
            Stmt::Return(head) => {
                let id = self.add_node(NodeKind::Return, head, frontier)?;
                self.route_return(vec![(id, None)])?;
                Ok(Vec::new())
            }
            Stmt::Raise(head) => {
                let id = self.add_node(NodeKind::Raise, head, frontier)?;
                // Inside a scope, its exception edges (added by add_node) are its exits.
                if self.scopes.is_empty() {
                    self.connect_end(vec![(id, None)])?;
                }
                Ok(Vec::new())
            }
            Stmt::Branch(branch) => self.branch(branch, frontier),
            Stmt::Loop(stmt) => self.loop_(stmt, frontier),
            Stmt::Try(stmt) => self.try_(stmt, frontier),
            Stmt::Break(transfer) => {
                self.route_break(frontier, transfer)?;
                Ok(Vec::new())
            }
            Stmt::Continue(transfer) => {
                self.route_continue(frontier, transfer)?;
                Ok(Vec::new())
            }
            Stmt::Fallthrough(loc) => {
                self.route_fallthrough(frontier, *loc)?;
                Ok(Vec::new())
            }
        }
    }

    fn branch(&mut self, stmt: &Branch, frontier: Frontier) -> Result<Frontier> {
        let id = self.add_node(NodeKind::Decision, &stmt.head, frontier)?;
        let mut out = Vec::new();
        if stmt.breakable {
            out = self.breakable_arms(&id, stmt)?;
        } else {
            for arm in &stmt.arms {
                let entry = vec![self.arm_entry(&id, arm)];
                out.extend(self.block(&arm.body, entry)?);
            }
        }
        if let Some(label) = stmt.default {
            out.push((id, Some(label.into())));
        }
        Ok(out)
    }

    fn arm_entry(&self, id: &Id, arm: &Arm) -> (Id, Option<Rc<str>>) {
        (id.clone(), Some(self.label(&arm.edge_label).into()))
    }

    fn breakable_arms(&mut self, id: &Id, stmt: &Branch) -> Result<Frontier> {
        self.break_targets.push(BreakTarget {
            name: stmt.name.clone(),
            breaks: Vec::new(),
        });
        let mut out = Vec::new();
        let mut carried = Vec::new();
        for (i, arm) in stmt.arms.iter().enumerate() {
            let mut entry = vec![self.arm_entry(id, arm)];
            entry.append(&mut carried);
            self.fallthroughs.push(FallthroughContext {
                has_next: i + 1 < stmt.arms.len(),
                loop_depth: self.loops.len(),
                incoming: Vec::new(),
            });
            out.extend(self.block(&arm.body, entry)?);
            carried = self
                .fallthroughs
                .pop()
                .map_or_else(Vec::new, |ctx| ctx.incoming);
        }
        out.extend(self.pop_breaks());
        Ok(out)
    }

    fn pop_breaks(&mut self) -> Frontier {
        self.break_targets
            .pop()
            .map_or_else(Vec::new, |target| target.breaks)
    }

    fn loop_(&mut self, stmt: &Loop, frontier: Frontier) -> Result<Frontier> {
        let id = self.add_node(NodeKind::Loop, &stmt.head, frontier)?;
        self.break_targets.push(BreakTarget {
            name: stmt.name.clone(),
            breaks: Vec::new(),
        });
        self.loops.push(LoopContext {
            id: id.clone(),
            name: stmt.name.clone(),
        });
        let body_end = self.block(&stmt.body, vec![(id.clone(), Some(stmt.enter.into()))])?;
        self.loops.pop();
        let breaks = self.pop_breaks();
        self.connect(body_end, &id)?;
        let exits = stmt
            .exit
            .map(|label| (id, Some(label.into())))
            .into_iter()
            .collect();
        let mut out = self.block(&stmt.orelse, exits)?;
        out.extend(breaks);
        Ok(out)
    }

    // -- graph primitives ---------------------------------------------------

    pub(super) fn node_id(&self, loc: SourceLocation, suffix: &str) -> Id {
        format!(
            "{}#L{}C{}{suffix}{}",
            self.chart.qualname, loc.line, loc.column, self.copy_suffix
        )
        .into()
    }

    /// Add a statement's node and its exception edges, and connect `frontier` to it.
    pub(super) fn add_node(
        &mut self,
        kind: NodeKind,
        head: &Head,
        frontier: Frontier,
    ) -> Result<Id> {
        let id = self.node_id(head.loc, "");
        self.push_node(Node {
            id: id.to_string(),
            kind,
            label: self.label(&head.label),
            location: Some(head.loc),
        })?;
        self.chart.calls.extend(head.calls.iter().map(|site| Call {
            node: id.to_string(),
            text: site.text.clone(),
            candidates: site.candidates.clone(),
            target: None,
        }));
        self.attach_exception(std::slice::from_ref(&id))?; // any statement can raise
        self.connect(frontier, &id)?;
        Ok(id)
    }

    /// Add the node that starts a copy of a `finally` body. It is not a statement of its own.
    pub(super) fn add_finally_node(
        &mut self,
        loc: SourceLocation,
        label: &str,
        frontier: Frontier,
    ) -> Result<Id> {
        let id = self.node_id(loc, "~finally");
        self.push_node(Node {
            id: id.to_string(),
            kind: NodeKind::Process,
            label: self.label(label),
            location: None,
        })?;
        self.connect(frontier, &id)?;
        Ok(id)
    }

    fn push_node(&mut self, node: Node) -> Result<()> {
        if self.chart.nodes.len() >= MAX_NODES {
            return Err(ChartError::TooLarge {
                limit: MAX_NODES,
                what: "nodes",
            });
        }
        self.chart.nodes.push(node);
        Ok(())
    }

    pub(super) fn connect(&mut self, frontier: Frontier, target: &Id) -> Result<()> {
        for (source, label) in frontier {
            self.add_edge(&source, target, label.as_deref())?;
        }
        Ok(())
    }

    pub(super) fn connect_end(&mut self, frontier: Frontier) -> Result<()> {
        let end = self.end.clone();
        self.connect(frontier, &end)
    }

    /// The only way edges are added, so the limit covers exception edges too.
    pub(super) fn add_edge(
        &mut self,
        source: &str,
        target: &str,
        label: Option<&str>,
    ) -> Result<()> {
        if self.chart.edges.len() >= MAX_EDGES {
            return Err(ChartError::TooLarge {
                limit: MAX_EDGES,
                what: "edges",
            });
        }
        self.chart.edges.push(Edge {
            source: source.to_owned(),
            target: target.to_owned(),
            label: label.map(str::to_owned),
        });
        Ok(())
    }

    fn label(&self, text: &str) -> String {
        shorten(text, self.options.max_label_length)
    }
}
