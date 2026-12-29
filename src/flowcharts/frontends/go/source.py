"""Decoded Go source text, the tree-sitter parse of it, label text and node locations."""

from __future__ import annotations

from collections.abc import Iterator

import tree_sitter_go
from tree_sitter import Language, Node, Parser, Tree

from flowcharts.frontends.base import SourceError
from flowcharts.ir import SourceLocation

_PARSER = Parser(Language(tree_sitter_go.language()))

# A line break between tokens is dropped (not replaced by one space) next to these.
_NO_SPACE_AFTER = b"([{"
_NO_SPACE_BEFORE = b")]},."
_DROPPED = frozenset({"comment"})
_VERBATIM = frozenset({"interpreted_string_literal", "raw_string_literal", "rune_literal"})


def named(node: Node) -> list[Node]:
    """Named children without comments, which can appear anywhere in a Go tree."""
    return [c for c in node.named_children if c.type not in _DROPPED]


class Source:
    """A parsed Go file. ``data`` is the UTF-8 encoding of ``text``, so tree-sitter's byte
    columns are UTF-8 byte offsets and rows match ``text``'s lines."""

    def __init__(self, text: str, path: str) -> None:
        self.path = path
        self.text = text
        self.data = text.encode()
        self.lines = self.data.split(b"\n")
        self.tree: Tree = _PARSER.parse(self.data)

    @classmethod
    def from_bytes(cls, raw: bytes, path: str) -> Source:
        if b"\x00" in raw:
            raise SourceError(path, "source code cannot contain null bytes")
        if raw.startswith(b"\xef\xbb\xbf"):
            raw = raw[3:]
        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError as e:
            raise SourceError(path, f"cannot decode source: {e}") from e
        text = text.replace("\r\n", "\n").replace("\r", "\n")
        return cls(text, path)

    # -- labels ---------------------------------------------------------------

    def source_text(self, node: Node) -> str:
        """The node's source with comments removed and line breaks between tokens joined by
        one space (none next to brackets, commas and dots). Same-line spacing and string/rune
        literals are kept verbatim."""
        parts: list[bytes] = []
        previous: Node | None = None
        dropped = False  # a comment sat in the gap (so the gap is whitespace)
        for leaf in _leaves(node):
            if leaf.type in _DROPPED:
                dropped = True
                continue
            parts.append(self._separator(previous, leaf, dropped))
            parts.append(self.data[leaf.start_byte : leaf.end_byte])
            previous, dropped = leaf, False
        return b"".join(parts).decode()

    def _separator(self, previous: Node | None, leaf: Node, dropped: bool) -> bytes:
        if previous is None:
            return b""
        gap = self.data[previous.end_byte : leaf.start_byte]
        if not gap:
            return b""
        if dropped or b"\n" in gap:
            return self._joined_gap(previous, leaf)
        return gap

    def _joined_gap(self, previous: Node, leaf: Node) -> bytes:
        """What replaces a line break between two tokens: one space, or nothing next to a
        bracket, comma or dot (so a wrapped call reads ``g(1, 2)``)."""
        before = self.data[previous.end_byte - 1 : previous.end_byte]
        after = self.data[leaf.start_byte : leaf.start_byte + 1]
        if before in _NO_SPACE_AFTER or after in _NO_SPACE_BEFORE:
            return b""
        return b" "

    # -- locations ------------------------------------------------------------

    def location(self, node: Node) -> SourceLocation:
        end = _last_leaf(node)
        return SourceLocation(
            line=node.start_point.row + 1,
            column=node.start_point.column,
            end_line=end.end_point.row + 1,
            end_column=end.end_point.column,
        )


def _leaves(node: Node) -> Iterator[Node]:
    """Tokens in source order, comments included; string and rune literals count as one."""
    stack = [node]  # not recursive: nested generators take quadratic time on a.b.c.…
    while stack:
        node = stack.pop()
        if node.child_count == 0 or node.type in _VERBATIM:
            yield node
        else:
            stack.extend(reversed(node.children))


def _last_leaf(node: Node) -> Node:
    """The last descendant that is not a comment."""
    for child in reversed(node.children):
        if child.type not in _DROPPED:
            return _last_leaf(child)
    return node
