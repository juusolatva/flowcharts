"""Convert tree-sitter Go statement nodes into model statements for the shared builder."""

from __future__ import annotations

from tree_sitter import Node

from pyflowcharts.cfg.model import (
    Arm,
    Block,
    Branch,
    Break,
    Continue,
    Loop,
    Step,
    Stmt,
    Terminal,
)
from pyflowcharts.frontends.go.source import Source, named
from pyflowcharts.ir import ChartOptions, NodeKind


def convert_body(func: Node, src: Source, options: ChartOptions) -> Block:
    """The function or method body as model statements."""
    return _Converter(src, options).block(func.child_by_field_name("body"))


def signature_label(func: Node, src: Source, options: ChartOptions) -> str:
    """Start-node signature label, respecting ``options.show_parameters``."""
    parts = ["func"]
    if (receiver := func.child_by_field_name("receiver")) is not None:
        parts.append(src.source_text(receiver))
    name = _field_text(func, "name", src)
    type_params = _field_text(func, "type_parameters", src)
    if not options.show_parameters:
        parts.append(f"{name}{type_params}(...)")
        return " ".join(parts)
    params = _field_text(func, "parameters", src)
    parts.append(f"{name}{type_params}{params}")
    if (result := func.child_by_field_name("result")) is not None:
        parts.append(src.source_text(result))
    return " ".join(parts)


def _field_text(node: Node, field: str, src: Source) -> str:
    child = node.child_by_field_name(field)
    return src.source_text(child) if child is not None else ""


def _block_nodes(block: Node | None) -> list[Node]:
    """Statements inside a Go ``block``, unwrapping its ``statement_list`` child."""
    if block is None:
        return []
    for child in named(block):
        if child.type == "statement_list":
            return named(child)
    return []


def _contains_call(node: Node | None) -> bool:
    """Whether ``node`` contains a ``call_expression`` without entering ``func_literal``."""
    if node is None or node.type == "func_literal":
        return False
    if node.type == "call_expression":
        return True
    return any(_contains_call(child) for child in node.children)


def _decl_has_call(node: Node) -> bool:
    """Whether any spec inside a ``var`` or ``const`` declaration initializes with a call."""
    if node.type in ("var_spec", "const_spec"):
        return _contains_call(node.child_by_field_name("value"))
    return any(_decl_has_call(child) for child in node.children)


def _is_always_true(node: Node | None) -> bool:
    """Whether a loop condition is literally ``true`` (optionally parenthesized)."""
    while node is not None and node.type == "parenthesized_expression":
        inner = named(node)
        node = inner[0] if len(inner) == 1 else None
    return node is not None and node.type == "true"


def _is_panic_call(expr: Node) -> bool:
    if expr.type != "call_expression":
        return False
    fn = expr.child_by_field_name("function")
    return fn is not None and fn.type == "identifier" and fn.text == b"panic"


class _Converter:
    def __init__(self, src: Source, options: ChartOptions) -> None:
        self.src = src
        self.options = options

    def block(self, block: Node | None) -> Block:
        return self.stmts(_block_nodes(block))

    def stmts(self, nodes: list[Node]) -> Block:
        out: list[Stmt] = []
        for node in nodes:
            out.extend(self.stmt(node))
        return tuple(out)

    def stmt(self, node: Node) -> tuple[Stmt, ...]:
        loc = self.src.location(node)
        match node.type:
            case "empty_statement":
                return ()
            case "block":
                return self.block(node)
            case "short_var_declaration" | "assignment_statement":
                hidden = not _contains_call(node.child_by_field_name("right"))
                return (Step(self.src.source_text(node), loc, hidden=hidden),)
            case "inc_statement" | "dec_statement":
                return (Step(self.src.source_text(node), loc, hidden=True),)
            case "var_declaration" | "const_declaration":
                return (Step(self.src.source_text(node), loc, hidden=not _decl_has_call(node)),)
            case "return_statement":
                values = named(node)
                if not values or not self.options.show_returns:
                    return (Terminal(NodeKind.RETURN, "return", loc),)
                return (
                    Terminal(NodeKind.RETURN, f"return {self.src.source_text(values[0])}", loc),
                )
            case "expression_statement":
                children = named(node)
                if len(children) == 1 and _is_panic_call(children[0]):
                    return (Terminal(NodeKind.RAISE, self.src.source_text(node), loc),)
                return (Step(self.src.source_text(node), loc),)
            case "if_statement":
                return self._if(node)
            case "for_statement":
                return (self._for(node),)
            case "break_statement":
                return (Break(loc),)
            case "continue_statement":
                return (Continue(loc),)
            case _:
                return (Step(self.src.source_text(node), loc),)

    def _if(self, node: Node) -> tuple[Stmt, ...]:
        out: list[Stmt] = []
        if (init := node.child_by_field_name("initializer")) is not None:
            out.extend(self.stmt(init))
        cond = self._text(node, "condition")
        arms = [Arm("True", self.block(node.child_by_field_name("consequence")))]
        default: str | None = "False"
        if (alt := node.child_by_field_name("alternative")) is not None:
            default = None
            if alt.type == "if_statement":
                arms.append(Arm("False", self._if(alt)))
            else:
                arms.append(Arm("False", self.block(alt)))
        out.append(Branch(f"if {cond}", self.src.location(node), tuple(arms), default))
        return tuple(out)

    def _for(self, node: Node) -> Loop:
        loc = self.src.location(node)
        body = self.block(node.child_by_field_name("body"))
        clause = next((c for c in named(node) if c.type != "block"), None)
        if clause is None:
            return Loop("for", loc, "True", None, body, ())
        label = f"for {self.src.source_text(clause)}"
        if clause.type == "range_clause":
            return Loop(label, loc, "next", "done", body, ())
        if clause.type == "for_clause":
            cond = clause.child_by_field_name("condition")
            exit_label = None if cond is None or _is_always_true(cond) else "False"
            return Loop(label, loc, "True", exit_label, body, ())
        exit_label = None if _is_always_true(clause) else "False"
        return Loop(label, loc, "True", exit_label, body, ())

    def _text(self, node: Node, field: str) -> str:
        return _field_text(node, field, self.src)
