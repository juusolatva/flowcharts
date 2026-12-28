//! Where `break`, `continue`, `fallthrough` and `return` go: to their target, or first to the
//! `finally` bodies they leave.

use super::builder::{ChartBuilder, ChartError, Frontier, Id};
use super::model::Transfer;
use crate::ir::SourceLocation;

type Result<T> = std::result::Result<T, ChartError>;

pub(super) struct BreakTarget {
    pub(super) name: Option<String>,
    /// Paths leaving the loop or breakable branch via `break`.
    pub(super) breaks: Frontier,
}

pub(super) struct LoopContext {
    pub(super) id: Id,
    pub(super) name: Option<String>,
}

pub(super) struct FallthroughContext {
    pub(super) has_next: bool,
    pub(super) loop_depth: usize,
    /// Paths leaving the current arm via `fallthrough`.
    pub(super) incoming: Frontier,
}

impl ChartBuilder<'_> {
    /// How many break targets, loops and switch arms enclose the current statement.
    pub(super) fn depths(&self) -> (usize, usize, usize) {
        (
            self.break_targets.len(),
            self.loops.len(),
            self.fallthroughs.len(),
        )
    }

    pub(super) fn route_break(&mut self, frontier: Frontier, transfer: &Transfer) -> Result<()> {
        let names = self.break_targets.iter().map(|t| t.name.as_deref());
        let index = find_target(names, transfer, "break")?;
        match self.pending.last_mut() {
            Some(ctx) if ctx.break_depth > index => ctx.defer_break(&transfer.target, frontier),
            _ => self.break_targets[index].breaks.extend(frontier),
        }
        Ok(())
    }

    pub(super) fn route_continue(&mut self, frontier: Frontier, transfer: &Transfer) -> Result<()> {
        let names = self.loops.iter().map(|l| l.name.as_deref());
        let index = find_target(names, transfer, "continue")?;
        match self.pending.last_mut() {
            Some(ctx) if ctx.loop_depth > index => {
                ctx.defer_continue(&transfer.target, frontier);
                Ok(())
            }
            _ => {
                let head = self.loops[index].id.clone();
                self.connect(frontier, &head)
            }
        }
    }

    pub(super) fn route_fallthrough(
        &mut self,
        frontier: Frontier,
        loc: SourceLocation,
    ) -> Result<()> {
        let depth = self.fallthroughs.len();
        let loops = self.loops.len();
        let target = self
            .fallthroughs
            .last_mut()
            .filter(|ctx| ctx.has_next && ctx.loop_depth == loops)
            .ok_or(ChartError::StrayTransfer {
                kind: "fallthrough",
                loc,
            })?;
        match self.pending.last_mut() {
            Some(ctx) if ctx.fallthrough_depth == depth => ctx.fallthroughs.extend(frontier),
            _ => target.incoming.extend(frontier),
        }
        Ok(())
    }

    /// A `return` runs every pending `finally` body (at any loop depth) on its way to `end`.
    pub(super) fn route_return(&mut self, frontier: Frontier) -> Result<()> {
        match self.pending.last_mut() {
            Some(ctx) => {
                ctx.returns.extend(frontier);
                Ok(())
            }
            None => self.connect_end(frontier),
        }
    }
}

/// Index of the innermost target that `transfer` names.
fn find_target<'n>(
    names: impl DoubleEndedIterator<Item = Option<&'n str>> + ExactSizeIterator,
    transfer: &Transfer,
    kind: &'static str,
) -> Result<usize> {
    let wanted = transfer.target.as_deref();
    names
        .enumerate()
        .rev()
        .find(|(_, name)| wanted.is_none() || *name == wanted)
        .map(|(i, _)| i)
        .ok_or(ChartError::StrayTransfer {
            kind,
            loc: transfer.loc,
        })
}
