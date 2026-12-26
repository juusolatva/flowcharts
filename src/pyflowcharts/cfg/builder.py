"""Build a function's flowchart (nodes and edges) from model statements.

The builder threads a *frontier* through the statements: the list of pending
``(node_id, edge_label)`` pairs whose outgoing edge should point at the next node.
A statement that ends the path (``Terminal``, ``Break``, ``Continue``) returns an
empty frontier.
"""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass

from pyflowcharts.cfg.finally_ import ExceptionScope, FinallyContext, emit_try
from pyflowcharts.cfg.model import (
    Block,
    Branch,
    Break,
    CallSite,
    Continue,
    Fallthrough,
    Loop,
    Step,
    Stmt,
    Terminal,
    Try,
)
from pyflowcharts.ir import Call, ChartOptions, Edge, Node, NodeKind, SourceLocation
from pyflowcharts.labels import shorten

Frontier = list[tuple[str, str | None]]

# Each `finally` body is copied for every way out of its `try`, so nesting cleanup inside
# cleanup multiplies the chart. Real code stays far below these (the largest function in a
# typical site-packages has a few hundred nodes); a crafted file is cut off before it can
# exhaust memory.
MAX_NODES = 10_000
MAX_EDGES = 4 * MAX_NODES


class ChartTooLarge(Exception):
    """The chart would exceed ``MAX_NODES`` nodes or ``MAX_EDGES`` edges. ``str()`` names
    the limit, e.g. ``more than 10000 nodes``."""

    def __init__(self, limit: int, what: str) -> None:
        super().__init__(f"more than {limit} {what}")


class StrayLoopTransfer(Exception):
    """A ``break``/``continue`` outside any loop (a syntax error the frontend reports)."""

    def __init__(self, kind: str, loc: SourceLocation) -> None:
        super().__init__(kind, loc)
        self.kind = kind
        self.loc = loc


@dataclass
class BreakTarget:
    name: str | None
    breaks: Frontier  # paths leaving the loop or breakable branch via `break`


@dataclass
class LoopContext:
    loop_id: str
    name: str | None


@dataclass
class FallthroughContext:
    has_next: bool
    loop_depth: int
    incoming: Frontier  # paths leaving the current arm via `fallthrough`

    def accepts(self, loop_depth: int) -> bool:
        return self.has_next and self.loop_depth == loop_depth


def build_chart(
    qualname: str,
    start_label: str,
    start_loc: SourceLocation,
    body: Block,
    options: ChartOptions,
) -> tuple[list[Node], list[Edge], list[Call]]:
    builder = ChartBuilder(qualname, options)
    start_id = f"{qualname}#start"
    builder.nodes.append(Node(start_id, NodeKind.START, builder.label(start_label), start_loc))
    builder.nodes.append(Node(builder.end_id, NodeKind.END, "end", None))
    builder.connect(builder.block(body, [(start_id, None)]), builder.end_id)
    return builder.nodes, builder.edges, builder.calls


class ChartBuilder:
    def __init__(self, qualname: str, options: ChartOptions) -> None:
        self.qualname = qualname
        self.options = options
        self.nodes: list[Node] = []
        self.edges: list[Edge] = []
        self.calls: list[Call] = []
        self.end_id = f"{qualname}#end"
        self.break_targets: list[BreakTarget] = []
        self.loops: list[LoopContext] = []
        self.fallthroughs: list[FallthroughContext] = []
        self.pending: list[FinallyContext] = []
        self.scopes: list[ExceptionScope] = []  # innermost last; nodes raise into scopes[-1]
        self.copy_suffix = ""
        self._reveal = False  # show hidden steps, because the block has nothing else

    # -- statements -----------------------------------------------------------

    def block(self, stmts: Block, frontier: Frontier) -> Frontier:
        saved = self._reveal
        # A block made only of hidden steps would look empty (e.g. an `if` whose True
        # and False edges meet at the same node), so it shows them anyway.
        self._reveal = not any(self._visible(stmt) for stmt in stmts)
        try:
            for stmt in stmts:
                frontier = self._stmt(stmt, frontier)
        finally:
            self._reveal = saved
        return frontier

    def _visible(self, stmt: Stmt) -> bool:
        """Whether the statement gets a node under the normal (non-reveal) rules."""
        return not (isinstance(stmt, Step) and stmt.hidden) or self.options.show_variables

    def _stmt(self, stmt: Stmt, frontier: Frontier) -> Frontier:
        match stmt:
            case Step(hidden=True) if not (self._reveal or self.options.show_variables):
                return frontier
            case Step(label=label, loc=loc, body=body, calls=calls):
                node_id = self.add_node(loc, NodeKind.PROCESS, label, calls=calls)
                self.connect(frontier, node_id)
                return self.block(body, [(node_id, None)])
            case Terminal(kind=kind, label=label, loc=loc, calls=calls):
                node_id = self.add_node(loc, kind, label, calls=calls)
                self.connect(frontier, node_id)
                if kind is NodeKind.RAISE and self.scopes:
                    return []  # its exception edges (added by add_node) are its exits
                if kind is NodeKind.RETURN:
                    self.route_return([(node_id, None)])
                else:
                    self.connect([(node_id, None)], self.end_id)
                return []
            case Branch():
                return self._branch(stmt, frontier)
            case Loop():
                return self._loop(stmt, frontier)
            case Break(loc=loc, target=target):
                self.route_break(frontier, loc, target)
                return []
            case Continue(loc=loc, target=target):
                self.route_continue(frontier, loc, target)
                return []
            case Fallthrough(loc=loc):
                self.route_fallthrough(frontier, loc)
                return []
            case Try():
                return emit_try(self, stmt, frontier)
        raise TypeError(f"unknown statement {stmt!r}")

    def _branch(self, stmt: Branch, frontier: Frontier) -> Frontier:
        node_id = self.add_node(stmt.loc, NodeKind.DECISION, stmt.label, calls=stmt.calls)
        self.connect(frontier, node_id)
        if stmt.breakable:
            out = self._breakable_branch(node_id, stmt)
        else:
            out = [
                edge
                for arm in stmt.arms
                for edge in self.block(arm.body, [(node_id, self.label(arm.edge_label))])
            ]
        if stmt.default is not None:
            out.append((node_id, stmt.default))
        return out

    def _breakable_branch(self, node_id: str, stmt: Branch) -> Frontier:
        break_target = BreakTarget(stmt.name, [])
        self.break_targets.append(break_target)
        out: Frontier = []
        carried: Frontier = []
        try:
            for i, arm in enumerate(stmt.arms):
                entry: Frontier = [(node_id, self.label(arm.edge_label)), *carried]
                ctx = FallthroughContext(i + 1 < len(stmt.arms), len(self.loops), [])
                self.fallthroughs.append(ctx)
                try:
                    out += self.block(arm.body, entry)
                finally:
                    self.fallthroughs.pop()
                carried = ctx.incoming
        finally:
            self.break_targets.pop()
        return out + break_target.breaks

    def _loop(self, stmt: Loop, frontier: Frontier) -> Frontier:
        node_id = self.add_node(stmt.loc, NodeKind.LOOP, stmt.label, calls=stmt.calls)
        self.connect(frontier, node_id)
        break_target = BreakTarget(stmt.name, [])
        self.break_targets.append(break_target)
        self.loops.append(LoopContext(node_id, stmt.name))
        try:
            body_end = self.block(stmt.body, [(node_id, stmt.enter)])
        finally:
            self.loops.pop()
            self.break_targets.pop()
        self.connect(body_end, node_id)
        out: Frontier = [(node_id, stmt.exit)] if stmt.exit is not None else []
        out = self.block(stmt.orelse, out)
        return out + break_target.breaks

    def route_break(
        self, frontier: Frontier, loc: SourceLocation, target: str | None = None
    ) -> None:
        idx = _find_target(self.break_targets, target)
        if idx is None:
            raise StrayLoopTransfer("break", loc)
        if self.pending and self.pending[-1].break_depth > idx:
            self.pending[-1].breaks.setdefault(target, []).extend(frontier)
        else:
            self.break_targets[idx].breaks.extend(frontier)

    def route_continue(
        self, frontier: Frontier, loc: SourceLocation, target: str | None = None
    ) -> None:
        idx = _find_target(self.loops, target)
        if idx is None:
            raise StrayLoopTransfer("continue", loc)
        if self.pending and self.pending[-1].loop_depth > idx:
            self.pending[-1].continues.setdefault(target, []).extend(frontier)
        else:
            self.connect(frontier, self.loops[idx].loop_id)

    def route_fallthrough(self, frontier: Frontier, loc: SourceLocation) -> None:
        if not self.fallthroughs:
            raise StrayLoopTransfer("fallthrough", loc)
        target = self.fallthroughs[-1]
        if not target.accepts(len(self.loops)):
            raise StrayLoopTransfer("fallthrough", loc)
        if self.pending and self.pending[-1].fallthrough_depth == len(self.fallthroughs):
            self.pending[-1].fallthroughs.extend(frontier)
        else:
            target.incoming.extend(frontier)

    def route_return(self, frontier: Frontier) -> None:
        """A ``return`` runs every pending ``finally`` body (at any loop depth) on its
        way to ``end``."""
        if self.pending:
            self.pending[-1].returns.extend(frontier)
        else:
            self.connect(frontier, self.end_id)

    def route_exception(self, frontier: Frontier) -> None:
        """Continue an exception that has finished its ``finally`` body: into the enclosing
        handlers or finally (as ``exception`` edges), else to ``end`` (it propagates out of
        the function)."""
        if self.scopes:
            self.scopes[-1].propagate(self, frontier)
        else:
            self.connect(frontier, self.end_id)

    @contextmanager
    def exception_scope(self, scope: ExceptionScope | None) -> Iterator[None]:
        """Make ``scope`` the target of exception edges for the block; ``None`` keeps the
        enclosing scope."""
        if scope is None:
            yield
            return
        self.scopes.append(scope)
        try:
            yield
        finally:
            self.scopes.pop()

    # -- graph primitives -----------------------------------------------------

    def node_id(self, loc: SourceLocation, suffix: str = "") -> str:
        return f"{self.qualname}#L{loc.line}C{loc.column}{suffix}{self.copy_suffix}"

    def add_node(
        self,
        loc: SourceLocation,
        kind: NodeKind,
        label: str,
        suffix: str = "",
        calls: tuple[CallSite, ...] = (),
    ) -> str:
        if len(self.nodes) >= MAX_NODES:
            raise ChartTooLarge(MAX_NODES, "nodes")
        node_id = self.node_id(loc, suffix)
        self.nodes.append(Node(node_id, kind, self.label(label), None if suffix else loc))
        self.calls += [Call(node_id, site.text, list(site.candidates), None) for site in calls]
        # Any statement can raise; synthetic (suffixed) nodes are not statements.
        if not suffix and self.scopes:
            self.scopes[-1].attach(self, [node_id])
        return node_id

    def connect(self, frontier: Frontier, target_id: str) -> None:
        for source_id, label in frontier:
            self.add_edge(source_id, target_id, label)

    def add_edge(self, source_id: str, target_id: str, label: str | None) -> None:
        """The only way edges are added, so the limit covers exception edges too."""
        if len(self.edges) >= MAX_EDGES:
            raise ChartTooLarge(MAX_EDGES, "edges")
        self.edges.append(Edge(source_id, target_id, label))

    def label(self, text: str) -> str:
        return shorten(text, self.options.max_label_length)


def _find_target(stack: list[BreakTarget] | list[LoopContext], target: str | None) -> int | None:
    """Index of the innermost matching target in ``stack``, or ``None``."""
    if target is None:
        return len(stack) - 1 if stack else None
    for i in range(len(stack) - 1, -1, -1):
        if stack[i].name == target:
            return i
    return None
