import shutil
from pathlib import Path

import pytest
from conftest import chart_of

from flowcharts.backends.dot import SHAPES, render, to_dot
from flowcharts.frontends.python import PythonFrontend
from flowcharts.ir import MODULE_QUALNAME, Chart, ChartOptions

needs_dot = pytest.mark.skipif(shutil.which("dot") is None, reason="Graphviz not installed")
IF_SRC = "def f(x):\n    if x > 0:\n        return 1\n    g()\n"


def line_for(src: str, node_id: str) -> str:
    return next(line for line in src.splitlines() if line.strip().startswith(f'"{node_id}" ['))


def test_nodes_have_shapes_and_tooltips():
    c = chart_of(IF_SRC)
    src = to_dot(c)
    for n in c.nodes:
        assert f"shape={SHAPES[n.kind]}" in line_for(src, n.id)
    decision = next(n.id for n in c.nodes if n.label == "if x > 0")
    assert 'tooltip="line 2"' in line_for(src, decision)


def test_edge_labels():
    src = to_dot(chart_of(IF_SRC))
    assert "label=True" in src
    assert "label=False" in src


def test_label_escaping():
    src = to_dot(chart_of('def f():\n    print("a\\nb", "it\'s")\n'))
    assert r"""print(\"a\\nb\", \"it's\")""" in src


def test_deterministic():
    assert to_dot(chart_of(IF_SRC)) == to_dot(chart_of(IF_SRC))


@needs_dot
def test_render_svg_and_png():
    c = chart_of(IF_SRC)
    assert b"<svg" in render(c, "svg")
    assert render(c, "png")[:8] == b"\x89PNG\r\n\x1a\n"


@needs_dot
def test_renders_whole_fixture():  # every fixture chart is valid DOT
    path = Path(__file__).parent / "fixtures" / "sample.py"
    for chart in (
        PythonFrontend().parse(path.read_bytes(), str(path), ChartOptions()).document.functions
    ):
        assert b"<svg" in render(chart, "svg")


def test_exception_edges_are_dashed():
    src = to_dot(chart_of("def f():\n    try:\n        a()\n    except E:\n        h()\n"))
    dashed = [line for line in src.splitlines() if "style=dashed" in line]
    assert len(dashed) == 1
    assert "label=exception" in dashed[0]


def _module_chart() -> Chart:
    c = chart_of("def f():\n    g()\n")
    return Chart(qualname=MODULE_QUALNAME, location=c.location, nodes=c.nodes, edges=c.edges)


def test_module_graph_name_is_quoted():
    assert to_dot(_module_chart()).startswith('digraph "<module>" {')


@needs_dot
def test_module_svg_title_keeps_brackets():
    assert b"<title>&lt;module&gt;</title>" in render(_module_chart(), "svg")


def test_control_characters_are_shown_as_escapes():  # `cat f.dot` must not drive the terminal
    out = to_dot(chart_of('def f():\n    g("\x1b]52;c;aGk=\x07\x7f\x9b é")\n'))
    assert r"\\x1b]52;c;aGk=\\x07\\x7f\\x9b é" in out
    assert not {"\x1b", "\x07", "\x7f", "\x9b"} & set(out)
