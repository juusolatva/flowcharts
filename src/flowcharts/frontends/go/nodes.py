"""Stateless AST query and scope-shadowing helpers for tree-sitter Go trees."""

from __future__ import annotations

from tree_sitter import Node

from flowcharts.cfg.model import Step, Stmt
from flowcharts.frontends.go.source import Source, named

BUILTINS = frozenset({"panic", "true"})


def root_of(node: Node) -> Node:
    while node.parent is not None:
        node = node.parent
    return node


def field_text(node: Node, field: str, src: Source) -> str:
    child = node.child_by_field_name(field)
    return src.source_text(child) if child is not None else ""


def name_text(node: Node | None) -> str:
    return (node.text or b"").decode() if node is not None else ""


def block_nodes(block: Node | None) -> list[Node]:
    """Statements inside a Go ``block``, unwrapping its ``statement_list`` child."""
    if block is None:
        return []
    return _statement_list(block)


def case_nodes(case: Node) -> list[Node]:
    """Statements inside a ``case`` or ``default`` clause."""
    return _statement_list(case)


def _statement_list(parent: Node) -> list[Node]:
    stmt_list = next((c for c in named(parent) if c.type == "statement_list"), None)
    return named(stmt_list) if stmt_list is not None else []


def is_call_node(node: Node) -> bool:
    """Whether ``node`` is a call (including 1-arg generic calls parsed as type conversions)."""
    if node.type == "call_expression":
        return True
    if node.type != "type_conversion_expression":
        return False
    target_type = node.child_by_field_name("type")
    return target_type is not None and target_type.type == "generic_type"


def contains_call(node: Node | None) -> bool:
    """Whether ``node`` contains a call without entering ``func_literal``."""
    if node is None or node.type == "func_literal":
        return False
    if is_call_node(node):
        return True
    return any(contains_call(child) for child in node.children)


def decl_has_call(node: Node) -> bool:
    """Whether any spec inside a ``var`` or ``const`` declaration initializes with a call."""
    if node.type in ("var_spec", "const_spec"):
        return contains_call(node.child_by_field_name("value"))
    return any(decl_has_call(child) for child in node.children)


def is_always_true(node: Node | None) -> bool:
    """Whether a loop condition is literally ``true`` (optionally parenthesized)."""
    while node is not None and node.type == "parenthesized_expression":
        inner = named(node)
        node = inner[0] if len(inner) == 1 else None
    return node is not None and node.type == "true"


def is_hidden_step(stmt: Stmt) -> bool:
    return isinstance(stmt, Step) and stmt.hidden


def is_panic_call(expr: Node) -> bool:
    if expr.type != "call_expression":
        return False
    fn = expr.child_by_field_name("function")
    return fn is not None and fn.type == "identifier" and fn.text == b"panic"


def label_target(node: Node) -> str | None:
    """The target label name of a ``break`` or ``continue`` statement, if any."""
    lbl = next((c for c in named(node) if c.type == "label_name"), None)
    return name_text(lbl) or None


def labeled_inner(node: Node) -> Node | None:
    """The inner statement wrapped by a ``labeled_statement``, or ``None`` if trailing."""
    return next((c for c in named(node) if c.type != "label_name"), None)


def decl_names(node: Node) -> set[str]:
    """Names declared directly by ``node`` (used to track shadowed built-ins)."""
    match node.type:
        case "short_var_declaration":
            return expr_list_names(node.child_by_field_name("left"))
        case "range_clause" | "receive_statement":
            if any(c.type == ":=" for c in node.children):
                return expr_list_names(node.child_by_field_name("left"))
            return set()
        case "labeled_statement":
            inner = labeled_inner(node)
            return decl_names(inner) if inner is not None else set()
        case "var_declaration" | "const_declaration" | "type_declaration":
            return _spec_names(node)
        case "function_declaration":
            name = name_text(node.child_by_field_name("name"))
            return {name} if name else set()
        case _:
            return set()


def expr_list_names(expr_list: Node | None) -> set[str]:
    if expr_list is None:
        return set()
    return {name_text(child) for child in named(expr_list)}


def _spec_names(node: Node) -> set[str]:
    names: set[str] = set()
    for child in named(node):
        if child.type.endswith("_spec_list"):
            names.update(_spec_names(child))
        elif child.type.endswith("_spec") or child.type == "type_alias":
            names.update(name_text(n) for n in child.children_by_field_name("name"))
    return names


def param_list_names(node: Node | None) -> set[str]:
    if node is None:
        return set()
    names: set[str] = set()
    for child in named(node):
        names.update(name_text(n) for n in child.children_by_field_name("name"))
    return names


def package_shadowed(root: Node) -> frozenset[str]:
    """The built-ins that the file's package-level declarations shadow. It reads all of them,
    so call it once per file, not once per function."""
    names: set[str] = set()
    for child in named(root):
        names.update(decl_names(child))
    return frozenset(names & BUILTINS)


def signature_shadowed(func: Node) -> frozenset[str]:
    """The built-ins that the function's receiver, parameters and results shadow."""
    names: set[str] = set()
    for field in ("receiver", "type_parameters", "parameters", "result"):
        names.update(param_list_names(func.child_by_field_name(field)))
    return frozenset(names & BUILTINS)
