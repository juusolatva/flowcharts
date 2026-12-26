"""Validate Go functions and top-level code using tree-sitter ERROR/MISSING nodes."""

from __future__ import annotations

from dataclasses import dataclass

from tree_sitter import Node

from pyflowcharts.frontends.base import Diagnostic
from pyflowcharts.frontends.go.discovery import Found
from pyflowcharts.frontends.go.source import Source

OUTSIDE = "syntax error outside functions; nearby code may be missing"


@dataclass(frozen=True)
class Validation:
    skipped: dict[str, Diagnostic]  # by qualname, in source order
    outside: Diagnostic | None


def validate(src: Source, functions: list[Found], path: str) -> Validation:
    root = src.tree.root_node
    if not root.has_error:
        return Validation({}, None)
    skipped: dict[str, Diagnostic] = {}
    for func in functions:
        if not func.node.has_error:
            continue
        line = first_error_line(func.node) or (func.node.start_point.row + 1)
        message = f"syntax error in '{func.qualname}'; function skipped"
        skipped[func.qualname] = Diagnostic(path, line, message, func.qualname)
    func_ids = frozenset(f.node.id for f in functions)
    outside_line = first_error_line(root, func_ids)
    outside = Diagnostic(path, outside_line, OUTSIDE, None) if outside_line is not None else None
    return Validation(skipped, outside)


def first_error_line(node: Node, skip_ids: frozenset[int] = frozenset()) -> int | None:
    """Line of the first ``ERROR``/``MISSING`` node in ``node``'s subtree, skipping any
    descendant whose ``node.id`` is in ``skip_ids``, or ``None``."""
    if not node.has_error:
        return None
    for child in node.children:
        if child.id in skip_ids:
            continue
        if child.is_error or child.is_missing:
            return child.start_point.row + 1
        if (line := first_error_line(child, skip_ids)) is not None:
            return line
    return None
