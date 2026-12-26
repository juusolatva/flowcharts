"""Go import declarations and import-path suffix candidate generation."""

from __future__ import annotations

import re
import unicodedata

from tree_sitter import Node

from pyflowcharts.frontends.go.nodes import name_text
from pyflowcharts.frontends.go.source import named
from pyflowcharts.ir import CallRef

_MAJOR_VERSION = re.compile(r"^v([2-9]|[1-9]\d+)$")


def parse_imports(root: Node) -> dict[str, list[str]]:
    """Map local import aliases in ``root`` to imported Go paths in source order.
    Blank (``_``) and dot (``.``) imports are skipped."""
    bindings: dict[str, list[str]] = {}
    for child in named(root):
        if child.type != "import_declaration":
            continue
        for spec in _import_specs(child):
            _record_spec(spec, bindings)
    return bindings


def _import_specs(decl: Node) -> list[Node]:
    specs: list[Node] = []
    for child in named(decl):
        if child.type == "import_spec":
            specs.append(child)
        elif child.type == "import_spec_list":
            specs.extend(s for s in named(child) if s.type == "import_spec")
    return specs


def _record_spec(spec: Node, bindings: dict[str, list[str]]) -> None:
    path_node = spec.child_by_field_name("path")
    import_path = name_text(path_node).strip('"`')
    if not import_path:
        return
    alias = _spec_alias(spec, import_path)
    if not alias:
        return
    paths = bindings.setdefault(alias, [])
    if import_path not in paths:
        paths.append(import_path)


def _spec_alias(spec: Node, import_path: str) -> str:
    name = spec.child_by_field_name("name")
    if name is None:
        return _default_alias(import_path)
    if name.type in ("blank_identifier", "dot"):
        return ""
    return name_text(name)


def _default_alias(import_path: str) -> str:
    segs = [s for s in import_path.split("/") if s]
    if not segs:
        return ""
    if len(segs) >= 2 and _MAJOR_VERSION.match(segs[-1]):
        return segs[-2]
    return segs[-1]


def import_candidates(paths: list[str], qualname: str) -> list[CallRef]:
    """Emit suffix candidates longest-first for every import path bound to an alias."""
    refs: list[CallRef] = []
    for raw_path in paths:
        norm = unicodedata.normalize("NFC", raw_path)
        segs = [s for s in norm.split("/") if s]
        refs.extend(CallRef("/".join(segs[i:]), qualname) for i in range(len(segs)))
    return list(dict.fromkeys(refs))
