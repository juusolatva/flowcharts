"""Graphviz backend: DOT source, plus SVG/PNG rendering through the ``dot`` executable."""

from __future__ import annotations

from typing import Literal

import graphviz

from flowcharts.backends.dot_runner import PICTURE_TIMEOUT, Warn, run_dot
from flowcharts.ir import EXCEPTION_LABEL, Chart, NodeKind
from flowcharts.text import escape_controls

SHAPES: dict[NodeKind, str] = {
    NodeKind.START: "oval",
    NodeKind.END: "oval",
    NodeKind.PROCESS: "box",
    NodeKind.DECISION: "diamond",
    NodeKind.LOOP: "hexagon",
    NodeKind.RETURN: "parallelogram",
    NodeKind.RAISE: "octagon",
}


def _label(text: str) -> str:
    # graphviz.escape() keeps backslashes in the text literal instead of DOT escapes like \n.
    return graphviz.escape(escape_controls(text))


def to_digraph(chart: Chart) -> graphviz.Digraph:
    graph = graphviz.Digraph(
        # nohtml: graphviz would leave a name like "<module>" unquoted, as an HTML-like ID.
        graphviz.nohtml(chart.qualname),
        graph_attr={"rankdir": "TB"},
        node_attr={"fontname": "Helvetica"},
        edge_attr={"fontname": "Helvetica"},
    )
    for node in chart.nodes:
        attrs = {"shape": SHAPES[node.kind]}
        if node.location is not None:
            attrs["tooltip"] = f"line {node.location.line}"
        graph.node(node.id, label=_label(node.label), **attrs)
    for edge in chart.edges:
        attrs = {}
        if edge.label is not None:
            attrs["label"] = _label(edge.label)
        if edge.label == EXCEPTION_LABEL:
            attrs["style"] = "dashed"
        graph.edge(edge.source, edge.target, **attrs)
    return graph


def to_dot(chart: Chart) -> str:
    return to_digraph(chart).source


def render(chart: Chart, fmt: Literal["svg", "png"], *, warn: Warn | None = None) -> bytes:
    """Render with Graphviz. Raises `DotNotFound` if ``dot`` is missing and `DotFailed` if
    it fails or takes longer than `PICTURE_TIMEOUT`; Graphviz warnings go to ``warn``."""
    return run_dot(to_dot(chart), fmt, timeout=PICTURE_TIMEOUT, warn=warn)
