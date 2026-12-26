"""Go import declarations and import-path suffix candidate generation."""

from __future__ import annotations

import re
import unicodedata

from tree_sitter import Node

from pyflowcharts.frontends.go.nodes import name_text
from pyflowcharts.frontends.go.source import named
from pyflowcharts.ir import CallRef

_MAJOR_VERSION = re.compile(r"^v([2-9]|[1-9]\d+)$")
_SIMPLE_ESCAPES = {
    "a": b"\a",
    "b": b"\b",
    "f": b"\f",
    "n": b"\n",
    "r": b"\r",
    "t": b"\t",
    "v": b"\v",
    "\\": b"\\",
    '"': b'"',
    "'": b"'",
}
_NUMERIC_WIDTHS = {"x": 2, "u": 4, "U": 8}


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
    import_path = _decode_import_path(path_node)
    if not import_path:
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
    quoted = len(raw) >= 2 and raw.startswith('"')
    inner = raw[1:-1] if quoted and raw.endswith('"') else raw
    return _unescape_go(inner)


def _unescape_go(text: str) -> str:
    if "\\" not in text:
        return text
    out = bytearray()
    i = 0
    while i < len(text):
        if text[i] != "\\" or i + 1 >= len(text):
            out.extend(text[i].encode("utf-8"))
            i += 1
            continue
        chunk, step = _decode_escape(text, i)
        out.extend(chunk)
        i += step
    return out.decode("utf-8", errors="replace")


def _decode_escape(text: str, pos: int) -> tuple[bytes, int]:
    ch = text[pos + 1]
    if ch in _SIMPLE_ESCAPES:
        return _SIMPLE_ESCAPES[ch], 2
    if ch in _NUMERIC_WIDTHS:
        return _decode_numeric(text, pos, ch)
    digits = text[pos + 1 : pos + 4]
    if len(digits) == 3 and all(c in "01234567" for c in digits):
        value = int(digits, 8)
        return (bytes([value]) if value <= 0xFF else digits.encode("utf-8")), 4
    return ch.encode("utf-8"), 2


def _decode_numeric(text: str, pos: int, kind: str) -> tuple[bytes, int]:
    width = _NUMERIC_WIDTHS[kind]
    digits = text[pos + 2 : pos + 2 + width]
    if len(digits) != width:
        return text[pos : pos + 2].encode("utf-8"), 2
    try:
        value = int(digits, 16)
    except ValueError:
        return text[pos : pos + 2].encode("utf-8"), 2
    if kind == "x":
        return bytes([value]), 2 + width
    if 0 <= value <= 0x10FFFF:
        return chr(value).encode("utf-8"), 2 + width
    return text[pos : pos + 2].encode("utf-8"), 2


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
    """Emit suffix candidates longest-first for every import path bound to an alias, plus a
    lowest-priority ``./<alias>`` fallback for imports targeting a scan-root Go package."""
    refs: list[CallRef] = []
    for raw_path in paths:
        norm = unicodedata.normalize("NFC", raw_path)
        segs = [s for s in norm.split("/") if s]
        refs.extend(CallRef("/".join(segs[i:]), qualname) for i in range(len(segs)))
        if alias := _default_alias(norm):
            refs.append(CallRef(f"./{alias}", qualname))
    return list(dict.fromkeys(refs))
