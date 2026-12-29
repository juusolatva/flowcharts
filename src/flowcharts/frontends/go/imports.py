"""Go import declarations and import-path suffix candidate generation."""

from __future__ import annotations

import re
import unicodedata
from collections.abc import Iterator

from tree_sitter import Node

from flowcharts.frontends.base import MAX_CANDIDATES, MAX_NAME
from flowcharts.frontends.go.nodes import name_text
from flowcharts.frontends.go.source import named
from flowcharts.ir import CallRef

_MAJOR_VERSION = re.compile(r"^v([2-9]|[1-9]\d+)$")
_SIMPLE_ESCAPES: dict[bytes, bytes] = {
    b"a": b"\a",
    b"b": b"\b",
    b"f": b"\f",
    b"n": b"\n",
    b"r": b"\r",
    b"t": b"\t",
    b"v": b"\v",
    b"\\": b"\\",
    b'"': b'"',
}
_GO_ESCAPE = re.compile(
    rb'\\([abfnrtv\\"]|[0-7]{3}|x[0-9a-fA-F]{2}|u[0-9a-fA-F]{4}|U[0-9a-fA-F]{8})'
)


def parse_imports(root: Node) -> dict[str, list[str]]:
    """Map local import aliases in ``root`` to imported Go paths in source order.
    Blank (``_``) and dot (``.``) imports and overlong paths are skipped."""
    bindings: dict[str, list[str]] = {}
    for spec in _all_import_specs(root):
        _record_spec(spec, bindings)
    return bindings


def _all_import_specs(root: Node) -> list[Node]:
    specs: list[Node] = []
    for decl in _nodes_of_type(root, "import_declaration"):
        specs.extend(_decl_specs(decl))
    return specs


def _decl_specs(decl: Node) -> list[Node]:
    specs = _nodes_of_type(decl, "import_spec")
    for spec_list in _nodes_of_type(decl, "import_spec_list"):
        specs.extend(_nodes_of_type(spec_list, "import_spec"))
    return specs


def _nodes_of_type(parent: Node, node_type: str) -> list[Node]:
    return [c for c in named(parent) if c.type == node_type]


def _record_spec(spec: Node, bindings: dict[str, list[str]]) -> None:
    path_node = spec.child_by_field_name("path")
    import_path = _decode_import_path(path_node)
    if not import_path or len(import_path) > MAX_NAME:
        return
    alias = _spec_alias(spec, import_path)
    if not alias:
        return
    paths = bindings.setdefault(alias, [])
    if import_path not in paths:
        paths.append(import_path)


def _decode_import_path(node: Node | None) -> str:
    if node is None:
        return ""
    raw = name_text(node)
    if node.type == "raw_string_literal":
        return raw.strip("`")
    inner = raw.removeprefix('"').removesuffix('"')
    return _unescape_go(inner)


def _unescape_go(text: str) -> str:
    raw = _GO_ESCAPE.sub(_replace_escape, text.encode("utf-8"))
    return raw.decode("utf-8", errors="replace")


def _replace_escape(match: re.Match[bytes]) -> bytes:
    token = match.group(1)
    if token in _SIMPLE_ESCAPES:
        return _SIMPLE_ESCAPES[token]
    prefix = token[:1]
    if prefix == b"x":
        return bytes([int(token[1:], 16)])
    if prefix in (b"u", b"U"):
        return _decode_unicode(token[1:], match.group(0))
    return _decode_octal(token, match.group(0))


def _decode_unicode(digits: bytes, fallback: bytes) -> bytes:
    codepoint = int(digits, 16)
    if codepoint > 0x10FFFF:
        return fallback
    if 0xD800 <= codepoint <= 0xDFFF:
        return fallback
    return chr(codepoint).encode("utf-8")


def _decode_octal(digits: bytes, fallback: bytes) -> bytes:
    value = int(digits, 8)
    return bytes([value]) if value <= 0xFF else fallback


def _spec_alias(spec: Node, import_path: str) -> str:
    name = spec.child_by_field_name("name")
    if name is None:
        return _default_alias(import_path)
    if name.type in ("blank_identifier", "dot"):
        return ""
    return name_text(name)


def _path_segments(import_path: str) -> list[str]:
    return [seg for seg in import_path.split("/") if seg]


def _default_alias(import_path: str) -> str:
    segs = _path_segments(import_path)
    if not segs:
        return ""
    if len(segs) >= 2 and _MAJOR_VERSION.match(segs[-1]):
        return segs[-2]
    return segs[-1]


def import_candidates(paths: list[str], qualname: str) -> list[CallRef]:
    """Emit suffix candidates longest-first for every import path bound to an alias, plus a
    lowest-priority ``./<alias>`` fallback for imports targeting a scan-root Go package. Only
    the first ``MAX_CANDIDATES`` are made, and an overlong ``qualname`` gives none."""
    if len(qualname) > MAX_NAME:
        return []
    refs: dict[CallRef, None] = {}
    for ref in (ref for raw_path in paths for ref in _candidates_for_path(raw_path, qualname)):
        refs[ref] = None
        if len(refs) == MAX_CANDIDATES:
            break
    return list(refs)


def _candidates_for_path(raw_path: str, qualname: str) -> Iterator[CallRef]:
    norm = unicodedata.normalize("NFC", raw_path)
    segs = _path_segments(norm)
    for i in range(len(segs)):
        yield CallRef("/".join(segs[i:]), qualname)
    if alias := _default_alias(norm):
        yield CallRef(f"./{alias}", qualname)
