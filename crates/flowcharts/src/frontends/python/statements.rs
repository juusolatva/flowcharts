//! Convert tree-sitter statement nodes into model statements for the shared builder.

use tree_sitter::Node;

use super::calls::Resolver;
use super::nodes::{always_true, assigned_value, between, is_docstring, is_type_alias};
use super::patterns::irrefutable;
use super::signature::{async_prefix, signature_label};
use crate::cfg::builder::ChartError;
use crate::cfg::model::{
    Arm, Block, Branch, CallSite, Handler, Head, Loop, Step, Stmt, Transfer, Try,
};
use crate::frontends::MAX_NESTING;
use crate::frontends::source::Source;
use crate::frontends::syntax::{child_of_kind, children, field, is_extra, named, only};
use crate::ir::ChartOptions;

type Result<T> = std::result::Result<T, ChartError>;

pub struct Converter<'a> {
    src: &'a Source,
    resolver: &'a Resolver<'a>,
    /// The chart's function, or `None` for the module chart.
    scope: Option<usize>,
    options: &'a ChartOptions,
    nesting: usize,
}

impl<'a> Converter<'a> {
    pub fn new(
        resolver: &'a Resolver<'a>,
        scope: Option<usize>,
        options: &'a ChartOptions,
    ) -> Self {
        Self {
            src: resolver.src,
            resolver,
            scope,
            options,
            nesting: 0,
        }
    }

    /// The function's body as model statements, with a leading docstring dropped.
    pub fn body_of(&mut self, function: Node<'_>) -> Result<Block> {
        field(function, "body").map_or(Ok(Vec::new()), |body| self.statements(body))
    }

    /// `parent`'s statements (a function body or the module) as model statements, with a
    /// leading docstring dropped.
    pub fn statements(&mut self, parent: Node<'_>) -> Result<Block> {
        let mut stmts = named(parent);
        if stmts.first().is_some_and(|s| is_docstring(*s, self.src)) {
            stmts.remove(0);
        }
        self.convert(stmts)
    }

    fn convert(&mut self, nodes: Vec<Node<'_>>) -> Result<Block> {
        self.nest(1)?;
        let mut out = Vec::new();
        for node in nodes {
            out.extend(self.stmt(node)?);
        }
        self.nesting -= 1;
        Ok(out)
    }

    fn nest(&mut self, levels: usize) -> Result<()> {
        self.nesting += levels;
        if self.nesting > MAX_NESTING {
            return Err(ChartError::TooDeep);
        }
        Ok(())
    }

    /// The statements of `node`'s block in `name`, if it has one.
    fn block(&mut self, node: Node<'_>, name: &str) -> Result<Block> {
        field(node, name).map_or(Ok(Vec::new()), |block| self.convert(named(block)))
    }

    fn else_block(&mut self, node: Node<'_>) -> Result<Block> {
        child_of_kind(node, "else_clause").map_or(Ok(Vec::new()), |c| self.block(c, "body"))
    }

    fn calls(&self, node: Node<'_>) -> Vec<CallSite> {
        self.resolver.sites(node, self.scope)
    }

    fn head(&self, node: Node<'_>, label: impl Into<String>) -> Head {
        Head::new(label, self.src.location(node), self.calls(node))
    }

    fn step(&self, node: Node<'_>, label: impl Into<String>) -> Stmt {
        Stmt::Step(Step {
            head: self.head(node, label),
            body: Vec::new(),
            hidden: false,
        })
    }

    /// An assignment of `value`, hidden unless the value contains a call.
    fn assignment(&self, node: Node<'_>, value: Option<Node<'_>>) -> Stmt {
        let has_call = value.is_some_and(|value| {
            let calls = &self.resolver.outline.calls;
            calls.within(value, self.scope).next().is_some()
        });
        Stmt::Step(Step {
            head: self.head(node, self.src.label(node)),
            body: Vec::new(),
            hidden: !has_call,
        })
    }

    fn stmt(&mut self, node: Node<'_>) -> Result<Option<Stmt>> {
        let transfer = || Transfer {
            loc: self.src.location(node),
            target: None,
        };
        Ok(Some(match node.kind() {
            "pass_statement" | "global_statement" | "nonlocal_statement" => return Ok(None),
            "expression_statement" => return Ok(self.expression(node)),
            "return_statement" => {
                let label = match named(node).first() {
                    Some(value) if self.options.show_returns => {
                        format!("return {}", self.src.label(*value))
                    }
                    _ => "return".into(),
                };
                Stmt::Return(self.head(node, label))
            }
            "raise_statement" => Stmt::Raise(self.head(node, self.src.label(node))),
            "break_statement" => Stmt::Break(transfer()),
            "continue_statement" => Stmt::Continue(transfer()),
            "if_statement" => Stmt::Branch(self.if_(node)?),
            "match_statement" => Stmt::Branch(self.match_(node)?),
            "for_statement" => {
                let target = self.src.field_label(node, "left");
                let values = self.src.field_label(node, "right");
                let label = format!("{}for {target} in {values}", async_prefix(node));
                Stmt::Loop(self.loop_(node, label, ("next", Some("done")))?)
            }
            "while_statement" => {
                let condition = field(node, "condition");
                let endless = condition.is_some_and(|c| always_true(c, self.src));
                let label = format!("while {}", self.src.field_label(node, "condition"));
                Stmt::Loop(self.loop_(node, label, ("True", (!endless).then_some("False")))?)
            }
            "try_statement" => Stmt::Try(self.try_(node)?),
            "with_statement" => {
                let clause = child_of_kind(node, "with_clause").map(|c| self.src.label(c));
                let label = format!("{}with {}", async_prefix(node), clause.unwrap_or_default());
                Stmt::Step(Step {
                    head: self.head(node, label),
                    body: self.block(node, "body")?,
                    hidden: false,
                })
            }
            "decorated_definition" => {
                let Some(definition) = field(node, "definition") else {
                    return Ok(None);
                };
                // The node is the definition's, and it owns the decorators' calls too.
                let mut head = self.definition(definition);
                head.calls = self.calls(node);
                Stmt::Step(Step {
                    head,
                    body: Vec::new(),
                    hidden: false,
                })
            }
            "function_definition" | "class_definition" => Stmt::Step(Step {
                head: self.definition(node),
                body: Vec::new(),
                hidden: false,
            }),
            "type_alias_statement" if !is_type_alias(node) => {
                // The grammar reads `type(x).a = v` as a PEP 695 alias; it is an assignment.
                self.assignment(node, assigned_value(node))
            }
            _ => self.step(node, self.src.label(node)),
        }))
    }

    fn definition(&self, node: Node<'_>) -> Head {
        let label = match node.kind() {
            "class_definition" => format!("class {}", self.src.field_label(node, "name")),
            _ => signature_label(node, self.src, self.options),
        };
        self.head(node, label)
    }

    fn expression(&self, node: Node<'_>) -> Option<Stmt> {
        let inner = only(&named(node));
        match inner.map(|inner| (inner.kind(), inner)) {
            Some(("ellipsis", _)) => None,
            Some(("assignment" | "augmented_assignment", inner)) => {
                Some(self.assignment(node, assigned_value(inner)))
            }
            _ => Some(self.step(node, self.src.label(node))),
        }
    }

    fn loop_(
        &mut self,
        node: Node<'_>,
        label: String,
        (enter, exit): (&'static str, Option<&'static str>),
    ) -> Result<Loop> {
        Ok(Loop {
            head: self.head(node, label),
            enter,
            exit,
            body: self.block(node, "body")?,
            orelse: self.else_block(node)?,
            name: None,
        })
    }

    /// An `if` with its `elif` and `else` clauses: each `elif` is a branch nested in the False
    /// arm of the one before it, which takes the clauses after it.
    fn if_(&mut self, node: Node<'_>) -> Result<Branch> {
        let mut clauses = vec![node];
        clauses.extend(
            children(node)
                .into_iter()
                .filter(|c| c.kind() == "elif_clause"),
        );
        // The chain nests as deeply as code written with `else: if` would.
        self.nest(clauses.len())?;
        let mut otherwise = child_of_kind(node, "else_clause")
            .map(|clause| self.block(clause, "body"))
            .transpose()?;
        let mut first = None;
        for (i, clause) in clauses.iter().enumerate().rev() {
            let mut arms = vec![Arm {
                edge_label: "True".into(),
                body: self.block(*clause, "consequence")?,
            }];
            let default = otherwise.is_none().then_some("False");
            arms.extend(otherwise.take().map(|body| Arm {
                edge_label: "False".into(),
                body,
            }));
            let label = format!("if {}", self.src.field_label(*clause, "condition"));
            let branch = Branch {
                head: self.head(*clause, label),
                arms,
                default,
                breakable: false,
                name: None,
            };
            if i == 0 {
                first = Some(branch);
            } else {
                otherwise = Some(vec![Stmt::Branch(branch)]);
            }
        }
        self.nesting -= clauses.len();
        first.ok_or(ChartError::TooDeep)
    }

    fn match_(&mut self, node: Node<'_>) -> Result<Branch> {
        let mut cases = field(node, "body").map(named).unwrap_or_default();
        cases.retain(|c| c.kind() == "case_clause");
        let mut arms = Vec::new();
        for case in &cases {
            let pattern = self.list_label(&between(*case, "case", &["guard", ":"]));
            let mut edge_label = format!("case {pattern}");
            if let Some(guard) = field(*case, "guard") {
                edge_label = format!("{edge_label} {}", self.src.label(guard));
            }
            arms.push(Arm {
                edge_label,
                body: self.block(*case, "consequence")?,
            });
        }
        let subject = self.list_label(&between(node, "match", &[":"]));
        let exhaustive = cases.last().is_some_and(|case| irrefutable(*case));
        Ok(Branch {
            head: self.head(node, format!("match {subject}")),
            arms,
            default: (!exhaustive).then_some("no match"),
            breakable: false,
            name: None,
        })
    }

    fn try_(&mut self, node: Node<'_>) -> Result<Try> {
        let mut handlers = Vec::new();
        let mut finalbody = None;
        for clause in children(node) {
            match clause.kind() {
                "except_clause" | "except_group_clause" => handlers.push(self.handler(clause)?),
                "finally_clause" => finalbody = Some(self.clause_block(clause)?),
                _ => {}
            }
        }
        Ok(Try {
            loc: self.src.location(node),
            body: self.block(node, "body")?,
            handlers,
            orelse: self.else_block(node)?,
            finalbody,
        })
    }

    /// The block of a clause whose grammar gives it no field name.
    fn clause_block(&mut self, clause: Node<'_>) -> Result<Block> {
        child_of_kind(clause, "block").map_or(Ok(Vec::new()), |block| self.convert(named(block)))
    }

    fn handler(&mut self, clause: Node<'_>) -> Result<Handler> {
        let mut parts = between(clause, "except", &[":", "block"]);
        let mut label = String::from("except");
        if parts.first().is_some_and(|part| part.kind() == "*") {
            label.push('*');
            parts.remove(0);
        }
        if !parts.is_empty() {
            label = format!("{label} {}", self.list_label(&parts)); // PEP 758: `except A, B:`
        }
        Ok(Handler {
            head: self.head(clause, label),
            body: self.clause_block(clause)?,
        })
    }

    /// Source text of a comma-separated list, keeping a trailing comma (`x,`).
    fn list_label(&self, nodes: &[Node<'_>]) -> String {
        let mut out = String::new();
        for node in nodes.iter().filter(|node| !is_extra(**node)) {
            if node.kind() != "," && !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&self.src.label(*node));
        }
        out
    }
}
