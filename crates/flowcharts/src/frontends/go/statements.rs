//! Convert tree-sitter Go statement nodes into model statements for the shared builder.

use tree_sitter::Node;

use super::calls::Resolver;
use super::nodes::{
    Shadowed, is_always_true, is_panic_call, label_target, labeled_inner, specs, statements,
};
use crate::cfg::builder::ChartError;
use crate::cfg::model::{Arm, Block, Branch, Head, Loop, Step, Stmt, Transfer};
use crate::frontends::MAX_NESTING;
use crate::frontends::source::Source;
use crate::frontends::syntax::{field, fields, named, only};
use crate::ir::{ChartOptions, SourceLocation};

type Result<T> = std::result::Result<T, ChartError>;

/// Edge label of a `default` clause, written or not. The others start with `case`.
const DEFAULT: &str = "default";

pub struct Converter<'a> {
    src: &'a Source,
    resolver: &'a Resolver<'a>,
    function: usize,
    options: &'a ChartOptions,
    nesting: usize,
    /// Whether the innermost `switch` or `select` arm allows `fallthrough`.
    in_expr_switch: bool,
}

impl<'a> Converter<'a> {
    pub fn new(resolver: &'a Resolver<'a>, function: usize, options: &'a ChartOptions) -> Self {
        Self {
            src: resolver.src,
            resolver,
            function,
            options,
            nesting: 0,
            in_expr_switch: false,
        }
    }

    /// The function or method body as model statements.
    pub fn body_of(&mut self, function: Node<'_>) -> Result<Block> {
        let signature = Shadowed::by_signature(function, self.src);
        let shadowed = self.resolver.package_shadows | signature;
        self.block(field(function, "body"), shadowed)
    }

    fn block(&mut self, block: Option<Node<'_>>, shadowed: Shadowed) -> Result<Block> {
        self.stmts(block.map(statements).unwrap_or_default(), shadowed)
    }

    fn stmts(&mut self, nodes: Vec<Node<'_>>, mut shadowed: Shadowed) -> Result<Block> {
        let mut out = Vec::new();
        for node in nodes {
            out.extend(self.stmt(node, shadowed)?);
            shadowed = shadowed | Shadowed::by(node, self.src);
        }
        Ok(out)
    }

    fn head(&self, node: Node<'_>, label: impl Into<String>) -> Head {
        let calls = self.resolver.sites(node, self.function);
        Head::new(label, self.src.location(node), calls)
    }

    fn step(&self, node: Node<'_>, hidden: bool) -> Stmt {
        Stmt::Step(Step {
            head: self.head(node, self.src.label(node)),
            body: Vec::new(),
            hidden,
        })
    }

    fn has_call(&self, node: Option<Node<'_>>) -> bool {
        node.is_some_and(|node| {
            let calls = &self.resolver.outline.calls;
            calls.within(node, Some(self.function)).next().is_some()
        })
    }

    fn stmt(&mut self, node: Node<'_>, shadowed: Shadowed) -> Result<Vec<Stmt>> {
        self.nesting += 1;
        if self.nesting > MAX_NESTING {
            return Err(ChartError::TooDeep);
        }
        let out = match node.kind() {
            "block" => self.nested_block(node, shadowed)?,
            "if_statement" => self.if_(node, shadowed)?,
            "labeled_statement" => self.labeled(node, shadowed)?,
            _ => match self.breakable(node, shadowed, None)? {
                Some(stmts) => stmts,
                None => self.simple(node, shadowed)?.into_iter().collect(),
            },
        };
        self.nesting -= 1;
        Ok(out)
    }

    /// The statements that a label can name in `break` and `continue`; `None` for others.
    fn breakable(
        &mut self,
        node: Node<'_>,
        shadowed: Shadowed,
        name: Option<String>,
    ) -> Result<Option<Vec<Stmt>>> {
        Ok(Some(match node.kind() {
            "for_statement" => vec![self.for_(node, shadowed, name)?],
            "expression_switch_statement" => self.expr_switch(node, shadowed, name)?,
            "type_switch_statement" => self.type_switch(node, shadowed, name)?,
            "select_statement" => vec![self.select(node, shadowed, name)?],
            _ => return Ok(None),
        }))
    }

    fn labeled(&mut self, node: Node<'_>, shadowed: Shadowed) -> Result<Vec<Stmt>> {
        let Some(inner) = labeled_inner(node) else {
            return Ok(Vec::new());
        };
        let name = field(node, "label").map(|label| self.src.raw(label).to_owned());
        match self.breakable(inner, shadowed, name)? {
            Some(stmts) => Ok(stmts),
            None => self.stmt(inner, shadowed),
        }
    }

    fn simple(&self, node: Node<'_>, shadowed: Shadowed) -> Result<Option<Stmt>> {
        let loc = self.src.location(node);
        let transfer = || Transfer {
            loc,
            target: label_target(node, self.src),
        };
        Ok(Some(match node.kind() {
            "empty_statement" => return Ok(None),
            "short_var_declaration" | "assignment_statement" => {
                self.step(node, !self.has_call(field(node, "right")))
            }
            "inc_statement" | "dec_statement" => self.step(node, !self.has_call(Some(node))),
            "var_declaration" | "const_declaration" => {
                let mut values = specs(node).into_iter().map(|spec| field(spec, "value"));
                self.step(node, !values.any(|value| self.has_call(value)))
            }
            "expression_statement"
                if !shadowed.panic_
                    && only(&named(node)).is_some_and(|e| is_panic_call(e, self.src)) =>
            {
                Stmt::Raise(self.head(node, self.src.label(node)))
            }
            "return_statement" => {
                let label = match named(node).first() {
                    Some(values) if self.options.show_returns => {
                        format!("return {}", self.src.label(*values))
                    }
                    _ => "return".into(),
                };
                Stmt::Return(self.head(node, label))
            }
            "break_statement" => Stmt::Break(transfer()),
            "continue_statement" => Stmt::Continue(transfer()),
            "fallthrough_statement" => self.fallthrough(loc)?,
            _ => self.step(node, false),
        }))
    }

    fn fallthrough(&self, loc: SourceLocation) -> Result<Stmt> {
        if !self.in_expr_switch {
            let kind = "fallthrough";
            return Err(ChartError::StrayTransfer { kind, loc });
        }
        Ok(Stmt::Fallthrough(loc))
    }

    /// Preserve the per-block reveal rule before flattening into the enclosing block.
    fn nested_block(&mut self, node: Node<'_>, shadowed: Shadowed) -> Result<Vec<Stmt>> {
        let mut inner = self.block(Some(node), shadowed)?;
        let is_hidden = |stmt: &Stmt| matches!(stmt, Stmt::Step(step) if step.hidden);
        if inner.iter().all(is_hidden) {
            for stmt in &mut inner {
                if let Stmt::Step(step) = stmt {
                    step.hidden = false;
                }
            }
        }
        Ok(inner)
    }

    /// The statements of an `if`'s or `switch`'s initializer, and what is shadowed after it.
    fn initializer(&mut self, node: Node<'_>, shadowed: Shadowed) -> Result<(Vec<Stmt>, Shadowed)> {
        match field(node, "initializer") {
            Some(init) => Ok((
                self.stmt(init, shadowed)?,
                shadowed | Shadowed::by(init, self.src),
            )),
            None => Ok((Vec::new(), shadowed)),
        }
    }

    fn if_(&mut self, node: Node<'_>, shadowed: Shadowed) -> Result<Vec<Stmt>> {
        let (mut out, shadowed) = self.initializer(node, shadowed)?;
        let mut arms = vec![Arm {
            edge_label: "True".into(),
            body: self.block(field(node, "consequence"), shadowed)?,
        }];
        let alternative = field(node, "alternative");
        if let Some(alternative) = alternative {
            let body = if alternative.kind() == "if_statement" {
                self.stmt(alternative, shadowed)?
            } else {
                self.block(Some(alternative), shadowed)?
            };
            arms.push(Arm {
                edge_label: "False".into(),
                body,
            });
        }
        let label = format!("if {}", self.src.field_label(node, "condition"));
        out.push(Stmt::Branch(Branch {
            head: self.head(node, label),
            arms,
            default: alternative.is_none().then_some("False"),
            breakable: false,
            name: None,
        }));
        Ok(out)
    }

    fn for_(&mut self, node: Node<'_>, shadowed: Shadowed, name: Option<String>) -> Result<Stmt> {
        let clause = named(node).into_iter().find(|c| c.kind() != "block");
        let (enter, exit, inner) = self.loop_edges(clause, shadowed);
        let label = match clause {
            Some(clause) => format!("for {}", self.src.label(clause)),
            None => "for".into(),
        };
        Ok(Stmt::Loop(Loop {
            head: self.head(node, label),
            enter,
            exit,
            body: self.block(field(node, "body"), inner)?,
            orelse: Vec::new(),
            name,
        }))
    }

    /// The labels of a loop's edges into and past its body, and what is shadowed in the body.
    fn loop_edges(
        &self,
        clause: Option<Node<'_>>,
        shadowed: Shadowed,
    ) -> (&'static str, Option<&'static str>, Shadowed) {
        let Some(clause) = clause else {
            return ("True", None, shadowed);
        };
        let (init, condition) = match clause.kind() {
            "range_clause" => {
                let inner = shadowed | Shadowed::by(clause, self.src);
                return ("next", Some("done"), inner);
            }
            "for_clause" => (field(clause, "initializer"), field(clause, "condition")),
            _ => (None, Some(clause)),
        };
        let declared = init.map(|init| Shadowed::by(init, self.src));
        let inner = shadowed | declared.unwrap_or_default();
        let endless = condition.is_none_or(|c| !inner.true_ && is_always_true(c));
        ("True", (!endless).then_some("False"), inner)
    }

    /// The arms of a `switch` or `select`.
    fn arms(&mut self, cases: Vec<Case<'_>>, allow_fallthrough: bool) -> Result<Vec<Arm>> {
        let saved = std::mem::replace(&mut self.in_expr_switch, allow_fallthrough);
        let mut arms = Vec::new();
        for case in cases {
            arms.push(Arm {
                body: self.stmts(statements(case.node), case.shadowed)?,
                edge_label: case.label,
            });
        }
        self.in_expr_switch = saved;
        Ok(arms)
    }

    fn expr_switch(
        &mut self,
        node: Node<'_>,
        shadowed: Shadowed,
        name: Option<String>,
    ) -> Result<Vec<Stmt>> {
        let (mut out, shadowed) = self.initializer(node, shadowed)?;
        let cases = cases(node, shadowed, |case| {
            format!("case {}", self.src.field_label(case, "value"))
        });
        let label = match field(node, "value") {
            Some(value) => format!("switch {}", self.src.label(value)),
            None => "switch".into(),
        };
        let head = self.head(node, label);
        out.push(switch(head, self.arms(cases, true)?, name));
        Ok(out)
    }

    fn type_switch(
        &mut self,
        node: Node<'_>,
        shadowed: Shadowed,
        name: Option<String>,
    ) -> Result<Vec<Stmt>> {
        let (mut out, mut shadowed) = self.initializer(node, shadowed)?;
        let mut label = format!("{}.(type)", self.src.field_label(node, "value"));
        if let Some(alias) = field(node, "alias") {
            shadowed = shadowed | Shadowed::by_list(alias, self.src);
            label = format!("{} := {label}", self.src.label(alias));
        }
        let cases = cases(node, shadowed, |case| {
            let mut types = fields(case, "type");
            types.retain(Node::is_named);
            let types: Vec<_> = types.into_iter().map(|t| self.src.label(t)).collect();
            format!("case {}", types.join(", "))
        });
        let head = self.head(node, format!("switch {label}"));
        out.push(switch(head, self.arms(cases, false)?, name));
        Ok(out)
    }

    fn select(&mut self, node: Node<'_>, shadowed: Shadowed, name: Option<String>) -> Result<Stmt> {
        let mut cases = cases(node, shadowed, |case| {
            format!("case {}", self.src.field_label(case, "communication"))
        });
        for case in &mut cases {
            if let Some(communication) = field(case.node, "communication") {
                case.shadowed = shadowed | Shadowed::by(communication, self.src);
            }
        }
        Ok(Stmt::Branch(Branch {
            head: self.head(node, "select"),
            arms: self.arms(cases, false)?,
            default: None,
            breakable: true,
            name,
        }))
    }
}

/// One `case` or `default` clause of a `switch` or `select`.
struct Case<'t> {
    node: Node<'t>,
    label: String,
    shadowed: Shadowed,
}

/// The clauses of a `switch` or `select`; `label` gives the edge label of all but `default`.
fn cases<'t>(
    parent: Node<'t>,
    shadowed: Shadowed,
    label: impl Fn(Node<'t>) -> String,
) -> Vec<Case<'t>> {
    let clauses = named(parent).into_iter().filter_map(|node| {
        let label = match node.kind() {
            "default_case" => DEFAULT.into(),
            "expression_case" | "type_case" | "communication_case" => label(node),
            _ => return None,
        };
        Some(Case {
            node,
            label,
            shadowed,
        })
    });
    clauses.collect()
}

fn switch(head: Head, arms: Vec<Arm>, name: Option<String>) -> Stmt {
    let has_default = arms.iter().any(|arm| arm.edge_label == DEFAULT);
    Stmt::Branch(Branch {
        head,
        arms,
        default: (!has_default).then_some(DEFAULT),
        breakable: true,
        name,
    })
}
