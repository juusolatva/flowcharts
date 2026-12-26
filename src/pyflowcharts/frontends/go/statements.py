"""Convert tree-sitter Go statement nodes into model statements for the shared builder."""

from __future__ import annotations

from dataclasses import replace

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
from pyflowcharts.ir import ChartOptions, NodeKind, SourceLocation

_BUILTINS = frozenset({"panic", "true"})


def convert_body(func: Node, src: Source, options: ChartOptions) -> Block:
    """The function or method body as model statements."""
    shadowed = _initial_shadowed(func, _root(func))
    return _Converter(src, options).block(func.child_by_field_name("body"), shadowed)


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


def _root(node: Node) -> Node:
    while node.parent is not None:
        node = node.parent
    return node


def _field_text(node: Node, field: str, src: Source) -> str:
    child = node.child_by_field_name(field)
    return src.source_text(child) if child is not None else ""


def _name_text(node: Node | None) -> str:
    return (node.text or b"").decode() if node is not None else ""


def _block_nodes(block: Node | None) -> list[Node]:
    """Statements inside a Go ``block``, unwrapping its ``statement_list`` child."""
    if block is None:
        return []
    stmt_list = next((c for c in named(block) if c.type == "statement_list"), None)
    return named(stmt_list) if stmt_list is not None else []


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


def _is_hidden_step(stmt: Stmt) -> bool:
    return isinstance(stmt, Step) and stmt.hidden


def _is_panic_call(expr: Node) -> bool:
    if expr.type != "call_expression":
        return False
    fn = expr.child_by_field_name("function")
    return fn is not None and fn.type == "identifier" and fn.text == b"panic"


def _decl_names(node: Node) -> set[str]:
    """Names declared directly by ``node`` (used to track shadowed built-ins)."""
    match node.type:
        case "short_var_declaration":
            return _expr_list_names(node.child_by_field_name("left"))
        case "range_clause":
            if any(c.type == ":=" for c in node.children):
                return _expr_list_names(node.child_by_field_name("left"))
            return set()
        case "var_declaration" | "const_declaration" | "type_declaration":
            return _spec_names(node)
        case "function_declaration":
            name = _name_text(node.child_by_field_name("name"))
            return {name} if name else set()
        case _:
            return set()


def _expr_list_names(expr_list: Node | None) -> set[str]:
    if expr_list is None:
        return set()
    return {_name_text(child) for child in named(expr_list)}


def _spec_names(node: Node) -> set[str]:
    names: set[str] = set()
    for child in named(node):
        if child.type.endswith("_spec_list"):
            names.update(_spec_names(child))
        elif child.type.endswith("_spec") or child.type == "type_alias":
            names.update(_name_text(n) for n in child.children_by_field_name("name"))
    return names


def _param_list_names(node: Node | None) -> set[str]:
    if node is None:
        return set()
    names: set[str] = set()
    for child in named(node):
        names.update(_name_text(n) for n in child.children_by_field_name("name"))
    return names


def _initial_shadowed(func: Node, root: Node) -> frozenset[str]:
    names: set[str] = set()
    for child in named(root):
        names.update(_decl_names(child))
    for field in ("receiver", "type_parameters", "parameters", "result"):
        names.update(_param_list_names(func.child_by_field_name(field)))
    return frozenset(names & _BUILTINS)


class _Converter:
    def __init__(self, src: Source, options: ChartOptions) -> None:
        self.src = src
        self.options = options

    def block(self, block: Node | None, shadowed: frozenset[str]) -> Block:
        return self.stmts(_block_nodes(block), shadowed)

    def stmts(self, nodes: list[Node], shadowed: frozenset[str]) -> Block:
        scope = set(shadowed)
        out: list[Stmt] = []
        for node in nodes:
            out.extend(self.stmt(node, frozenset(scope)))
            scope.update(_decl_names(node) & _BUILTINS)
        return tuple(out)

    def stmt(self, node: Node, shadowed: frozenset[str]) -> list[Stmt]:
        loc = self.src.location(node)
        match node.type:
            case "empty_statement":
                return []
            case "block":
                return self._nested_block(node, shadowed)
            case "short_var_declaration" | "assignment_statement":
                hidden = not _contains_call(node.child_by_field_name("right"))
                return [Step(self.src.source_text(node), loc, hidden=hidden)]
            case "inc_statement" | "dec_statement":
                return [Step(self.src.source_text(node), loc, hidden=not _contains_call(node))]
            case "var_declaration" | "const_declaration":
                return [Step(self.src.source_text(node), loc, hidden=not _decl_has_call(node))]
            case "return_statement":
                return [self._return(node, loc)]
            case "expression_statement":
                return [self._expression(node, loc, shadowed)]
            case "if_statement":
                return self._if(node, shadowed)
            case "for_statement":
                return [self._for(node, shadowed)]
            case "break_statement":
                return [Break(loc)]
            case "continue_statement":
                return [Continue(loc)]
            case _:
                return [Step(self.src.source_text(node), loc)]

    def _nested_block(self, node: Node, shadowed: frozenset[str]) -> list[Stmt]:
        """Preserve the per-block reveal rule before flattening into the enclosing block."""
        inner = self.block(node, shadowed)
        if not inner:
            return []
        if all(_is_hidden_step(s) for s in inner):
            return [replace(s, hidden=False) for s in inner if isinstance(s, Step)]
        return list(inner)

    def _return(self, node: Node, loc: SourceLocation) -> Terminal:
        values = named(node)
        if not values or not self.options.show_returns:
            return Terminal(NodeKind.RETURN, "return", loc)
        return Terminal(NodeKind.RETURN, f"return {self.src.source_text(values[0])}", loc)

    def _expression(self, node: Node, loc: SourceLocation, shadowed: frozenset[str]) -> Stmt:
        children = named(node)
        is_panic = "panic" not in shadowed and len(children) == 1 and _is_panic_call(children[0])
        if is_panic:
            return Terminal(NodeKind.RAISE, self.src.source_text(node), loc)
        return Step(self.src.source_text(node), loc)

    def _if(self, node: Node, shadowed: frozenset[str]) -> list[Stmt]:
        scope = set(shadowed)
        out: list[Stmt] = []
        if (init := node.child_by_field_name("initializer")) is not None:
            out.extend(self.stmt(init, frozenset(scope)))
            scope.update(_decl_names(init) & _BUILTINS)
        inner_shadowed = frozenset(scope)
        arms = [Arm("True", self.block(node.child_by_field_name("consequence"), inner_shadowed))]
        default: str | None = "False"
        if (alt := node.child_by_field_name("alternative")) is not None:
            default = None
            alt_body = (
                tuple(self._if(alt, inner_shadowed))
                if alt.type == "if_statement"
                else self.block(alt, inner_shadowed)
            )
            arms.append(Arm("False", alt_body))
        cond = self._text(node, "condition")
        out.append(Branch(f"if {cond}", self.src.location(node), tuple(arms), default))
        return out

    def _for(self, node: Node, shadowed: frozenset[str]) -> Loop:
        loc = self.src.location(node)
        body_node = node.child_by_field_name("body")
        clause = next((c for c in named(node) if c.type != "block"), None)
        if clause is None:
            return Loop("for", loc, "True", None, self.block(body_node, shadowed), ())
        if clause.type == "range_clause":
            label = f"for {self.src.source_text(clause)}"
            inner_shadowed = shadowed | (_decl_names(clause) & _BUILTINS)
            return Loop(label, loc, "next", "done", self.block(body_node, inner_shadowed), ())
        return self._cond_for(node, clause, shadowed)

    def _cond_for(self, node: Node, clause: Node, shadowed: frozenset[str]) -> Loop:
        loc = self.src.location(node)
        label = f"for {self.src.source_text(clause)}"
        body_node = node.child_by_field_name("body")
        inner_shadowed = shadowed
        cond: Node | None = clause
        if clause.type == "for_clause":
            init = clause.child_by_field_name("initializer")
            if init is not None:
                inner_shadowed = shadowed | (_decl_names(init) & _BUILTINS)
            cond = clause.child_by_field_name("condition")
        always_true = "true" not in inner_shadowed and _is_always_true(cond)
        exit_label = None if cond is None or always_true else "False"
        return Loop(label, loc, "True", exit_label, self.block(body_node, inner_shadowed), ())

    def _text(self, node: Node, field: str) -> str:
        return _field_text(node, field, self.src)
