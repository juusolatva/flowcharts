//! Language-neutral statement model that frontends produce and the builder consumes.
//!
//! Every statement carries the source location its node is identified by.

use crate::ir::{CallRef, SourceLocation};

pub type Block = Vec<Stmt>;

/// A call written in a statement: the callee's source text and where it may go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallSite {
    pub text: String,
    pub candidates: Vec<CallRef>,
}

/// What every statement with its own node has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub label: String,
    pub loc: SourceLocation,
    pub calls: Vec<CallSite>,
}

impl Head {
    pub fn new(label: impl Into<String>, loc: SourceLocation, calls: Vec<CallSite>) -> Self {
        Self {
            label: label.into(),
            loc,
            calls,
        }
    }
}

/// One process node; `body` (if any) continues from it, e.g. a `with` block.
///
/// `hidden` steps (plain assignments) are shown only with `show_variables` or when their whole
/// block would otherwise be empty (the reveal rule).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub head: Head,
    pub body: Block,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arm {
    pub edge_label: String,
    pub body: Block,
}

/// A decision node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub head: Head,
    pub arms: Vec<Arm>,
    /// An extra edge label that falls through to the next statement without a body (e.g.
    /// `False` for an `if` without `else`).
    pub default: Option<&'static str>,
    /// Set when `break` can exit the branch (such as `switch` or `select`).
    pub breakable: bool,
    /// Label for targeted `break`.
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loop {
    pub head: Head,
    pub enter: &'static str,
    /// `None` means only `break` leaves the loop.
    pub exit: Option<&'static str>,
    pub body: Block,
    pub orelse: Block,
    /// Label for targeted `break`/`continue`.
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handler {
    pub head: Head,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Try {
    pub loc: SourceLocation,
    pub body: Block,
    pub handlers: Vec<Handler>,
    pub orelse: Block,
    /// `None` means no `finally` clause; an empty block is a clause with no nodes.
    pub finalbody: Option<Block>,
}

/// `break` or `continue`, to the innermost target or the one labelled `target`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub loc: SourceLocation,
    pub target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stmt {
    Step(Step),
    Branch(Branch),
    Loop(Loop),
    Try(Try),
    /// A node that leads straight to `end`, through any pending `finally`.
    Return(Head),
    /// A node that leads to the enclosing handlers, or to `end` without any.
    Raise(Head),
    Break(Transfer),
    Continue(Transfer),
    /// Transfers control from one arm of a breakable [`Branch`] into the next arm's body.
    Fallthrough(SourceLocation),
}
