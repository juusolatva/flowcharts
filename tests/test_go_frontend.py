import textwrap

import pytest
from conftest import assert_graph_integrity

from flowcharts.backends import dot, mermaid
from flowcharts.cfg import builder
from flowcharts.frontends.base import ParseResult, SourceError
from flowcharts.frontends.go import GoFrontend, calls, nodes, statements
from flowcharts.ir import ChartOptions, NodeKind
from flowcharts.serialize import from_json, to_json


def parse(text: str, **opts) -> ParseResult:
    return GoFrontend().parse(textwrap.dedent(text).encode(), "t.go", ChartOptions(**opts))


def test_end_to_end_document_and_source_text():
    raw = b"\xef\xbb\xbfpackage main\r\n\r\nfunc hello(name string) {\r\n    println(name)\r\n}\r\n"
    r = GoFrontend().parse(raw, "hello.go", ChartOptions())
    assert isinstance(r, ParseResult)
    assert r.warnings == ()
    assert r.source_text.startswith("package main\n")
    assert "\r" not in r.source_text
    doc = r.document
    assert (doc.source, doc.language, doc.schema_version, doc.module, doc.module_name) == (
        "hello.go",
        "go",
        3,
        None,
        "./main",
    )
    assert [f.qualname for f in doc.functions] == ["hello"]
    assert_graph_integrity(doc.functions[0])


def test_module_name_fallback_when_package_missing():
    r = GoFrontend().parse(b"func f() {}\n", "fallback.go", ChartOptions())
    assert r.document.module_name == "fallback"


def test_broken_neighbour_is_skipped_and_others_charted():
    r = parse("""
        package main

        func good() { work() }

        func broken() {
            x :=
        }

        func alsoGood() { work() }
    """)
    assert [c.qualname for c in r.document.functions] == ["good", "alsoGood"]
    assert [(w.line, w.qualname) for w in r.warnings] == [(7, "broken")]
    assert str(r.warnings[0]) == "t.go:7: warning: syntax error in 'broken'; function skipped"


def test_outside_error_ordered_first():
    r = parse("""
        package main

        var = = 1
        func good() { work() }
        func broken() {
            x :=
        }
    """)
    assert [c.qualname for c in r.document.functions] == ["good"]
    assert [(w.line, w.qualname) for w in r.warnings] == [(4, None), (7, "broken")]


def test_stray_break_and_continue_skip_function():
    for stmt in ("break", "continue"):
        r = parse(f"package main\nfunc f() {{\n    {stmt}\n}}\n")
        assert r.document.functions == []
        assert [(w.line, w.qualname) for w in r.warnings] == [(3, "f")]
        assert str(r.warnings[0]) == "t.go:3: warning: syntax error in 'f'; function skipped"


def test_too_large_function_is_skipped_and_others_charted(monkeypatch):
    monkeypatch.setattr(builder, "MAX_NODES", 4)
    r = parse("""
        package main

        func big() {
            a()
            b()
            c()
            d()
        }

        func small() {
            return
        }
    """)
    assert [c.qualname for c in r.document.functions] == ["small"]
    assert [str(w) for w in r.warnings] == [
        "t.go:4: warning: 'big' is too large to chart (more than 4 nodes); function skipped"
    ]


def test_too_deeply_nested_is_a_source_error():
    deep = "+".join(["1"] * 5000)
    with pytest.raises(SourceError, match="too deeply nested"):
        parse(f"package main\nfunc f() {{ x := {deep} }}\n")


def test_json_round_trip_and_determinism():
    src = """
        package main

        func (s *Srv) Run(n int) error {
            for i := 0; i < n; i++ {
                if err := step(i); err != nil {
                    return err
                }
            }
            return nil
        }
    """
    r1 = parse(src)
    r2 = parse(src)
    j1 = to_json(r1.document)
    j2 = to_json(r2.document)
    assert j1 == j2
    assert from_json(j1) == r1.document
    c1, c2 = r1.document.functions[0], r2.document.functions[0]
    assert dot.to_dot(c1) == dot.to_dot(c2)
    assert mermaid.to_mermaid(c1) == mermaid.to_mermaid(c2)
    assert_graph_integrity(c1)


def test_package_level_shadowing_reaches_every_function():
    text = """
        package p
        func panic(v any) {}
        func f() { panic(1) }
        func g() { panic(2) }
    """
    charts = {f.qualname: f for f in parse(text).document.functions}
    for name in ("f", "g"):
        kinds = {n.kind for n in charts[name].nodes}
        assert NodeKind.RAISE not in kinds
        assert NodeKind.END in kinds


def test_package_declarations_are_scanned_once_per_file(monkeypatch):
    # Once per function made the time to chart a file grow with the square of its size.
    scans = []
    scan = nodes.package_shadowed
    for module in (calls, statements):
        monkeypatch.setattr(module, "package_shadowed", lambda r: (scans.append(r), scan(r))[1])
    functions = parse("package p\n" + "func f() {}\n" * 20).document.functions
    assert len(functions) == 20
    assert len(scans) == 1
