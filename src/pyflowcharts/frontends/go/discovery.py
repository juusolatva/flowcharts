"""Find every top-level Go function and method in a tree-sitter tree and read its signature."""

from __future__ import annotations

from dataclasses import dataclass

from tree_sitter import Node

from pyflowcharts.frontends.go.source import Source, named
from pyflowcharts.ir import Parameter, ParamKind


@dataclass(frozen=True)
class Found:
    node: Node
    qualname: str
    name: str
    receiver_type: str | None = None
    receiver_name: str | None = None


def find_functions(root: Node) -> list[Found]:
    """Every top-level ``function_declaration`` and ``method_declaration`` in source order,
    including those inside ``ERROR`` nodes. Valid bodyless prototypes are skipped."""
    finder = _Finder()
    finder.walk(root)
    return finder.found


class _Finder:
    def __init__(self) -> None:
        self.found: list[Found] = []
        self._seen: set[str] = set()

    def walk(self, node: Node) -> None:
        for child in node.children:
            match child.type:
                case "function_declaration":
                    self._add_func(child)
                case "method_declaration":
                    self._add_method(child)
                case _:
                    self.walk(child)

    def _add_func(self, node: Node) -> None:
        if _skip_declaration(node):
            return
        name = _text(node.child_by_field_name("name"))
        if not name:
            return
        qualname = self._unique(name, node.start_point.row + 1, node.start_point.column)
        self.found.append(Found(node, qualname, name))

    def _add_method(self, node: Node) -> None:
        if _skip_declaration(node):
            return
        name = _text(node.child_by_field_name("name"))
        if not name:
            return
        recv_type, recv_name = _receiver_info(node)
        base = f"{recv_type}.{name}" if recv_type else name
        qualname = self._unique(base, node.start_point.row + 1, node.start_point.column)
        self.found.append(Found(node, qualname, name, recv_type, recv_name))

    def _unique(self, qualname: str, line: int, col: int) -> str:
        if qualname in self._seen:
            candidate = f"{qualname}@L{line}"
            qualname = f"{qualname}@L{line}C{col}" if candidate in self._seen else candidate
        self._seen.add(qualname)
        return qualname


def _skip_declaration(node: Node) -> bool:
    """Valid extern/assembly declarations have no body and no parse error."""
    return node.child_by_field_name("body") is None and not node.has_error


def _receiver_info(method: Node) -> tuple[str | None, str | None]:
    recv = method.child_by_field_name("receiver")
    if recv is None:
        return None, None
    for param in named(recv):
        if param.type == "parameter_declaration":
            raw_name = _text(param.child_by_field_name("name"))
            recv_name = raw_name if raw_name and raw_name != "_" else None
            return _base_type_name(param.child_by_field_name("type")), recv_name
    return None, None


def _base_type_name(node: Node | None) -> str | None:
    """Unwrap pointers, parentheses and generic arguments down to the receiver type name."""
    if node is None:
        return None
    match node.type:
        case "type_identifier" | "identifier":
            return _text(node) or None
        case "generic_type":
            return _base_type_name(node.child_by_field_name("type"))
        case "pointer_type" | "parenthesized_type" | "type_elem":
            for child in named(node):
                if (name := _base_type_name(child)) is not None:
                    return name
            return None
        case _:
            return None


def _text(node: Node | None) -> str:
    return (node.text or b"").decode() if node is not None else ""


def parameters(func: Node, src: Source) -> list[Parameter]:
    params = func.child_by_field_name("parameters")
    if params is None:
        return []
    out: list[Parameter] = []
    for node in named(params):
        match node.type:
            case "parameter_declaration":
                type_node = node.child_by_field_name("type")
                annotation = src.source_text(type_node) if type_node is not None else None
                names = [_text(n) for n in node.children_by_field_name("name")] or [""]
                for name in names:
                    out.append(Parameter(name, annotation, None, ParamKind.POSITIONAL_ONLY))
            case "variadic_parameter_declaration":
                type_node = node.child_by_field_name("type")
                annotation = src.source_text(type_node) if type_node is not None else None
                name = _text(node.child_by_field_name("name"))
                out.append(Parameter(name, annotation, None, ParamKind.VAR_POSITIONAL))
    return out


def returns(func: Node, src: Source) -> str | None:
    node = func.child_by_field_name("result")
    return src.source_text(node) if node is not None else None


def package_name(root: Node) -> str | None:
    clause = next((c for c in root.children if c.type == "package_clause"), None)
    if clause is None:
        return None
    ident = next((p for p in named(clause) if p.type == "package_identifier"), None)
    return _text(ident) or None
