"""Find Go calls and the charts they may reach (static, best-effort)."""

from __future__ import annotations

import unicodedata
from collections.abc import Iterator, Sequence
from pathlib import PurePath, PurePosixPath

from tree_sitter import Node

from flowcharts.cfg.model import CallSite
from flowcharts.frontends.go.discovery import Found, package_name
from flowcharts.frontends.go.imports import import_candidates, parse_imports
from flowcharts.frontends.go.nodes import (
    is_call_node,
    name_text,
    package_shadowed,
    param_list_names,
)
from flowcharts.frontends.go.source import Source, named
from flowcharts.ir import CallRef


def package_module_name(root: Node, path: str, key: PurePosixPath | None) -> str:
    """Derive a Go file's ``module_name`` from its output key and ``package`` clause.
    Scan-root/single files use ``./<package>`` so they never merge with a child directory of
    the same name; directory-walked files share their parent directory, with external
    ``_test`` packages qualified by their full parent path."""
    pkg_raw = package_name(root)
    pkg = unicodedata.normalize("NFC", pkg_raw) if pkg_raw else ""
    eff_key = key if key is not None else PurePosixPath(PurePath(path).stem)
    parts = tuple(unicodedata.normalize("NFC", p) for p in eff_key.parts)
    if len(parts) <= 1:
        return _root_module_name(pkg, parts)
    parent = "/".join(parts[:-1])
    if _is_external_test_pkg(pkg, parts[-2]):
        return f"{parent} ({pkg})"
    return parent


def _root_module_name(pkg: str, parts: tuple[str, ...]) -> str:
    if pkg:
        return f"./{pkg}"
    return parts[0] if parts else ""


def _is_external_test_pkg(pkg: str, dir_name: str) -> bool:
    return bool(pkg) and pkg.endswith("_test") and pkg != dir_name


def call_roots(stmt: Node) -> list[Node]:
    """The subtrees whose calls the statement's node owns."""
    match stmt.type:
        case "if_statement":
            return _fields(stmt, "condition")
        case "for_statement":
            return [c for c in named(stmt) if c.type != "block"]
        case "expression_switch_statement":
            return _expr_switch_roots(stmt)
        case "type_switch_statement":
            return _fields(stmt, "value")
        case "select_statement":
            return _select_roots(stmt)
        case (
            "block"
            | "labeled_statement"
            | "empty_statement"
            | "break_statement"
            | "continue_statement"
            | "fallthrough_statement"
            | "goto_statement"
        ):
            return []
        case _:
            return [stmt]


def _expr_switch_roots(stmt: Node) -> list[Node]:
    roots = _fields(stmt, "value")
    for child in named(stmt):
        if child.type == "expression_case":
            roots.extend(_fields(child, "value"))
    return roots


def _select_roots(stmt: Node) -> list[Node]:
    roots: list[Node] = []
    for child in named(stmt):
        if child.type == "communication_case":
            roots.extend(_fields(child, "communication"))
    return roots


def _fields(node: Node, *names: str) -> list[Node]:
    return [c for name in names if (c := node.child_by_field_name(name)) is not None]


class Resolver:
    """Finds a Go file's call sites and their candidate targets."""

    def __init__(self, root: Node, functions: list[Found], module_name: str, src: Source) -> None:
        self.functions = functions
        self.module_name = module_name
        self.src = src
        self.package_shadowed = package_shadowed(root)
        self._imports = parse_imports(root)
        self._by_id = {f.node.id: f for f in functions}
        self._params = {f.node.id: _shadowed_params(f.node) for f in functions}

    def scope_for(self, func: Node) -> Found | None:
        return self._by_id.get(func.id)

    def sites(self, roots: Sequence[Node], scope: Found | None) -> tuple[CallSite, ...]:
        """Every call in ``roots``, in pre-order, skipping ``func_literal`` bodies."""
        out: list[CallSite] = []
        for root in roots:
            for call in _calls(root):
                base = _callee_base(_callee_node(call))
                if base is None:
                    continue
                refs = tuple(dict.fromkeys(self._candidates(base, scope)))
                out.append(CallSite(self.src.source_text(base), refs))
        return tuple(out)

    def _candidates(self, callee: Node, scope: Found | None) -> list[CallRef]:
        parts = _callee_parts(callee)
        if not parts:
            return []
        first, rest = parts[0], parts[1:]
        if _is_param_shadowed(first, scope, self._params):
            return []
        if scope is not None and scope.receiver_name == first:
            return self._receiver_target(scope, rest)
        return self._pkg_or_import_targets(first, rest)

    def _pkg_or_import_targets(self, first: str, rest: list[str]) -> list[CallRef]:
        if not rest:
            return [CallRef(self.module_name, first)] if self.module_name else []
        if len(rest) != 1:
            return []
        paths = self._imports.get(first)
        return import_candidates(paths, rest[0]) if paths else []

    def _receiver_target(self, scope: Found, rest: list[str]) -> list[CallRef]:
        if not scope.receiver_type or not self.module_name:
            return []
        if len(rest) != 1:
            return []
        return [CallRef(self.module_name, f"{scope.receiver_type}.{rest[0]}")]


def _is_param_shadowed(name: str, scope: Found | None, params: dict[int, frozenset[str]]) -> bool:
    if scope is None:
        return False
    return name in params.get(scope.node.id, frozenset())


def _shadowed_params(func: Node) -> frozenset[str]:
    names = param_list_names(func.child_by_field_name("parameters"))
    names.update(param_list_names(func.child_by_field_name("result")))
    names.update(param_list_names(func.child_by_field_name("type_parameters")))
    names.update(_receiver_type_params(func))
    return frozenset(names)


def _receiver_type_params(func: Node) -> set[str]:
    recv = func.child_by_field_name("receiver")
    if recv is None:
        return set()
    names: set[str] = set()
    _collect_type_args(recv, names)
    return names


def _collect_type_args(node: Node, out: set[str]) -> None:
    if node.type == "type_arguments":
        _collect_type_idents(node, out)
        return
    for child in named(node):
        _collect_type_args(child, out)


def _collect_type_idents(node: Node, out: set[str]) -> None:
    if node.type == "type_identifier":
        if text := name_text(node):
            out.add(text)
        return
    for child in named(node):
        _collect_type_idents(child, out)


def _calls(node: Node) -> Iterator[Node]:
    if node.type == "func_literal":
        return
    if is_call_node(node):
        yield node
    for child in node.children:
        yield from _calls(child)


def _callee_node(call: Node) -> Node | None:
    if call.type == "call_expression":
        fn = call.child_by_field_name("function")
        return None if fn is None or fn.type == "func_literal" else fn
    return call.child_by_field_name("type")


def _callee_base(node: Node | None) -> Node | None:
    while node is not None:
        if node.type == "generic_type":
            node = node.child_by_field_name("type")
        elif node.type == "index_expression":
            node = node.child_by_field_name("operand")
        else:
            break
    return node


def _callee_parts(callee: Node) -> list[str]:
    """``pkg.Fn`` as ``["pkg", "Fn"]``; ``[]`` unless it is a chain of plain names."""
    match callee.type:
        case "identifier" | "type_identifier" | "package_identifier" | "field_identifier":
            text = name_text(callee)
            return [text] if text else []
        case "parenthesized_expression":
            inner = named(callee)
            return _callee_parts(inner[0]) if len(inner) == 1 else []
        case "selector_expression":
            return _pair_parts(callee, "operand", "field")
        case "qualified_type":
            return _pair_parts(callee, "package", "name")
        case _:
            return []


def _pair_parts(node: Node, left_field: str, right_field: str) -> list[str]:
    left = node.child_by_field_name(left_field)
    right = node.child_by_field_name(right_field)
    if left is None or right is None:
        return []
    head = _callee_parts(left)
    tail = name_text(right)
    return [*head, tail] if head and tail else []
