//! `try`/`except`/`finally` handling for the chart builder.
//!
//! Every node inside a `try` body raises into a [`Scope`]: straight to the handler nodes, or
//! into a pending frontier when the exception must run the finally body first.
//!
//! A `finally` body is drawn once per path that runs it: the normal path, and one copy per
//! pending `break`/`continue`/`fallthrough`/`return`/exception that left the `try` body, so
//! each copy continues to its own target (the next statement, the loop exit, the loop head,
//! `end` or the enclosing handlers). Copies nothing reaches are not drawn.

use super::builder::{ChartBuilder, ChartError, Frontier, Id};
use super::model::{Block, Head, Transfer, Try};
use crate::ir::{EXCEPTION_LABEL, NodeKind, SourceLocation};

type Result<T> = std::result::Result<T, ChartError>;

/// Where exceptions raised by the nodes of a block go.
#[derive(Clone)]
pub(super) enum Scope {
    /// Straight to these handler nodes.
    Handlers(Vec<Id>),
    /// To the `finally (exception)` copy of the pending context with this index.
    Finally(usize),
}

/// Paths that must run a finally body first, one copy of it per kind and target.
#[derive(Default)]
pub(super) struct FinallyContext {
    // How many targets of each kind enclosed the `try` when it began.
    pub(super) break_depth: usize,
    pub(super) loop_depth: usize,
    pub(super) fallthrough_depth: usize,
    breaks: Vec<(Option<String>, Frontier)>,
    continues: Vec<(Option<String>, Frontier)>,
    pub(super) fallthroughs: Frontier,
    pub(super) returns: Frontier,
    exceptions: Frontier,
}

impl FinallyContext {
    pub(super) fn defer_break(&mut self, target: &Option<String>, frontier: Frontier) {
        defer(&mut self.breaks, target, frontier);
    }

    pub(super) fn defer_continue(&mut self, target: &Option<String>, frontier: Frontier) {
        defer(&mut self.continues, target, frontier);
    }

    /// The copies to draw after the normal one, in a fixed order.
    fn into_routes(self) -> Vec<(Route, Frontier)> {
        let breaks = self.breaks.into_iter().map(|(t, f)| (Route::Break(t), f));
        let continues = self
            .continues
            .into_iter()
            .map(|(t, f)| (Route::Continue(t), f));
        breaks
            .chain(continues)
            .chain([
                (Route::Fallthrough, self.fallthroughs),
                (Route::Return, self.returns),
                (Route::Exception, self.exceptions),
            ])
            .filter(|(_, pending)| !pending.is_empty())
            .collect()
    }
}

fn defer(paths: &mut Vec<(Option<String>, Frontier)>, target: &Option<String>, frontier: Frontier) {
    match paths.iter_mut().find(|(name, _)| name == target) {
        Some((_, pending)) => pending.extend(frontier),
        None => paths.push((target.clone(), frontier)),
    }
}

/// A `finally` clause: the location of its `try`, and its body.
#[derive(Clone, Copy)]
struct Finally<'a> {
    loc: SourceLocation,
    body: &'a Block,
}

/// What a path does after its copy of the finally body.
enum Route {
    Break(Option<String>),
    Continue(Option<String>),
    Fallthrough,
    Return,
    Exception,
}

impl Route {
    /// The node-ID suffix and the label detail of the copy.
    fn names(&self) -> (String, String) {
        let (kind, target) = match self {
            Self::Break(target) => ("break", target.as_deref()),
            Self::Continue(target) => ("continue", target.as_deref()),
            Self::Fallthrough => ("fallthrough", None),
            Self::Return => ("return", None),
            Self::Exception => ("exception", None),
        };
        match target {
            Some(target) => (format!("{kind}.{target}"), format!("{kind} {target}")),
            None => (kind.into(), kind.into()),
        }
    }
}

impl ChartBuilder<'_> {
    pub(super) fn try_(&mut self, stmt: &Try, frontier: Frontier) -> Result<Frontier> {
        let head = Head::new("try", stmt.loc, Vec::new());
        let id = self.add_node(NodeKind::Process, &head, frontier)?;
        let to_finally = stmt.finalbody.is_some().then(|| {
            let (break_depth, loop_depth, fallthrough_depth) = self.depths();
            self.pending.push(FinallyContext {
                break_depth,
                loop_depth,
                fallthrough_depth,
                ..FinallyContext::default()
            });
            Scope::Finally(self.pending.len() - 1)
        });
        // Handler nodes are created after the body (to keep node order), but their IDs are
        // known up front so body nodes can point at them.
        let handlers: Vec<Id> = stmt
            .handlers
            .iter()
            .map(|handler| self.node_id(handler.head.loc, ""))
            .collect();
        let body_scope = if handlers.is_empty() {
            to_finally.clone()
        } else {
            Some(Scope::Handlers(handlers))
        };
        let mut normal = self.scoped(body_scope, |b| b.block(&stmt.body, vec![(id, None)]))?;
        // Exceptions in `else` and in handlers are not caught by this `try`: they run its
        // finally copy if there is one, else they belong to the enclosing scope.
        normal = self.scoped(to_finally, |b| {
            let mut out = b.block(&stmt.orelse, normal)?;
            for handler in &stmt.handlers {
                let id = b.add_node(NodeKind::Process, &handler.head, Vec::new())?;
                out.extend(b.block(&handler.body, vec![(id, None)])?);
            }
            Ok(out)
        })?;
        match &stmt.finalbody {
            Some(body) => self.finally_copies(
                Finally {
                    loc: stmt.loc,
                    body,
                },
                normal,
            ),
            None => Ok(normal),
        }
    }

    /// Run `build` with `scope` as the target of exception edges; `None` keeps the enclosing
    /// scope.
    fn scoped(
        &mut self,
        scope: Option<Scope>,
        build: impl FnOnce(&mut Self) -> Result<Frontier>,
    ) -> Result<Frontier> {
        let depth = self.scopes.len();
        self.scopes.extend(scope);
        let out = build(self)?;
        self.scopes.truncate(depth);
        Ok(out)
    }

    fn finally_copies(&mut self, clause: Finally<'_>, normal: Frontier) -> Result<Frontier> {
        let loc = clause.loc;
        let context = self.pending.pop().unwrap_or_default();
        // Every copy, the plain one included, is drawn only when some path reaches it.
        let result = if normal.is_empty() {
            normal
        } else {
            self.finally_copy(clause, normal, "finally")?
        };
        // Transfers run their own copy of the finally body, then continue the transfer (which
        // outer `finally` blocks, loops and handlers route in turn). A finally body that ends
        // the path itself (e.g. its own `continue`) yields an empty frontier and overrides it.
        for (route, pending) in context.into_routes() {
            let (suffix, detail) = route.names();
            let saved = self.copy_suffix.len();
            // Name the owning `try`, so copy paths through nested try blocks stay unique.
            self.copy_suffix
                .push_str(&format!("~{suffix}@L{}C{}", loc.line, loc.column));
            let label = format!("finally ({detail})");
            let out = self.finally_copy(clause, pending, &label)?;
            self.follow(route, out, loc)?;
            self.copy_suffix.truncate(saved);
        }
        Ok(result)
    }

    fn finally_copy(
        &mut self,
        clause: Finally<'_>,
        entry: Frontier,
        label: &str,
    ) -> Result<Frontier> {
        let id = self.add_finally_node(clause.loc, label, entry)?;
        self.block(clause.body, vec![(id, None)])
    }

    fn follow(&mut self, route: Route, frontier: Frontier, loc: SourceLocation) -> Result<()> {
        match route {
            Route::Break(target) => self.route_break(frontier, &Transfer { loc, target }),
            Route::Continue(target) => self.route_continue(frontier, &Transfer { loc, target }),
            Route::Fallthrough => self.route_fallthrough(frontier, loc),
            Route::Return => self.route_return(frontier),
            Route::Exception => self.route_exception(frontier),
        }
    }

    /// Add an `exception` edge from each node to every target of the innermost scope.
    pub(super) fn attach_exception(&mut self, sources: &[Id]) -> Result<()> {
        match self.scopes.last().cloned() {
            Some(Scope::Handlers(handlers)) => {
                for source in sources {
                    for handler in &handlers {
                        self.add_edge(source, handler, Some(EXCEPTION_LABEL))?;
                    }
                }
            }
            Some(Scope::Finally(index)) => {
                let raised = sources
                    .iter()
                    .map(|id| (id.clone(), Some(EXCEPTION_LABEL.into())));
                self.pending[index].exceptions.extend(raised);
            }
            None => {}
        }
        Ok(())
    }

    /// Continue an exception that has finished its `finally` body: into the enclosing handlers
    /// or finally (as `exception` edges), else to `end` (it propagates out of the function).
    fn route_exception(&mut self, frontier: Frontier) -> Result<()> {
        let Some(scope) = self.scopes.last() else {
            return self.connect_end(frontier);
        };
        // The copy's last node raised into this scope already (it is a statement), so it gets
        // no second edge.
        let sources: Vec<Id> = frontier
            .into_iter()
            .map(|(source, _)| source)
            .filter(|source| !self.raises_into(scope, source))
            .collect();
        self.attach_exception(&sources)
    }

    fn raises_into(&self, scope: &Scope, source: &Id) -> bool {
        match scope {
            Scope::Handlers(handlers) => self
                .chart
                .edges
                .iter()
                .any(|e| *e.source == **source && handlers.iter().any(|h| **h == *e.target)),
            Scope::Finally(index) => self.pending[*index]
                .exceptions
                .iter()
                .any(|(id, _)| id == source),
        }
    }
}
