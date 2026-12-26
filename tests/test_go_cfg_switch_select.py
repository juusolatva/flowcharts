"""CFG tests for Go switch, type switch, select, labels, fallthrough, and goto."""

import textwrap

import pytest
from conftest import assert_graph_integrity, flow

from pyflowcharts.cfg.builder import StrayLoopTransfer, build_chart
from pyflowcharts.frontends.go import GoFrontend
from pyflowcharts.frontends.go.discovery import find_functions
from pyflowcharts.frontends.go.source import Source
from pyflowcharts.frontends.go.statements import convert_body, signature_label
from pyflowcharts.ir import ChartOptions, FunctionChart, NodeKind


def chart(text: str, **opts) -> FunctionChart:
    src = Source.from_bytes(textwrap.dedent(text).encode(), "t.go")
    found = find_functions(src.tree.root_node)[0]
    options = ChartOptions(**opts)
    loc = src.location(found.node)
    body = convert_body(found.node, src, options)
    nodes, edges, calls = build_chart(
        found.qualname, signature_label(found.node, src, options), loc, body, options
    )
    return FunctionChart(
        qualname=found.qualname,
        name=found.name,
        is_async=False,
        parameters=[],
        returns=None,
        location=loc,
        nodes=nodes,
        edges=edges,
        calls=calls,
    )


def labels(c: FunctionChart) -> set[str]:
    return {n.label for n in c.nodes}


def test_expression_switch_tagged_default_and_implicit_default():
    with_default = chart("""
        package p
        func f(x int) {
            switch x {
            case 1, 2:
                a()
            default:
                b()
            }
            after()
        }
    """)
    assert_graph_integrity(with_default)
    assert flow(with_default) == {
        ("func f(x int)", "switch x", None),
        ("switch x", "a()", "case 1, 2"),
        ("switch x", "b()", "default"),
        ("a()", "after()", None),
        ("b()", "after()", None),
        ("after()", "end", None),
    }

    no_default = chart("""
        package p
        func f(x int) {
            switch x {
            case 1:
                a()
            }
            after()
        }
    """)
    assert ("switch x", "after()", "default") in flow(no_default)


def test_expression_switch_tagless_and_initializers():
    tagless = chart("""
        package p
        func f(x int) {
            switch {
            case x > 0:
                a()
            case x < 0:
                b()
            }
        }
    """)
    assert {
        ("switch", "a()", "case x > 0"),
        ("switch", "b()", "case x < 0"),
        ("switch", "end", "default"),
    } <= flow(tagless)

    with_init = chart("""
        package p
        func f() {
            switch n := load(); n {
            case 1:
                a()
            }
            switch m := check(); {
            case m > 0:
                b()
            }
        }
    """)
    assert_graph_integrity(with_init)
    assert {
        ("func f()", "n := load()", None),
        ("n := load()", "switch n", None),
        ("switch n", "a()", "case 1"),
        ("a()", "m := check()", None),
        ("switch n", "m := check()", "default"),
        ("m := check()", "switch", None),
        ("switch", "b()", "case m > 0"),
    } <= flow(with_init)

    hidden = chart("package p\nfunc f() { switch n := 0; n { case 1: a() } }\n")
    assert "n := 0" not in labels(hidden)
    shown = chart("package p\nfunc f() { switch n := 0; n { case 1: a() } }\n", show_variables=True)
    assert "n := 0" in labels(shown)


def test_switch_empty_body_and_empty_case():
    empty_sw = chart("package p\nfunc f(x int) {\n    switch x {}\n    after()\n}\n")
    assert ("switch x", "after()", "default") in flow(empty_sw)

    empty_case = chart("""
        package p
        func f(x int) {
            switch x {
            case 1:
                a()
            case 2:
            }
            after()
        }
    """)
    assert ("switch x", "after()", "case 2") in flow(empty_case)
    assert ("switch x", "after()", "default") in flow(empty_case)


def test_break_and_continue_inside_switch_in_loop():
    c = chart("""
        package p
        func f(xs []int) {
            for _, x := range xs {
                switch x {
                case 1:
                    a()
                    break
                    dead()
                case 2:
                    b()
                    continue
                }
                afterSwitch()
            }
            afterLoop()
        }
    """)
    edges = flow(c)
    assert ("a()", "afterSwitch()", None) in edges
    assert ("a()", "afterLoop()", None) not in edges
    assert ("b()", "for _, x := range xs", None) in edges
    assert ("afterSwitch()", "for _, x := range xs", None) in edges
    assert not any(tgt == "dead()" for _, tgt, _ in edges)


def test_fallthrough_chains_empty_cases_and_default_first():
    chain = chart("""
        package p
        func f(x int) {
            switch x {
            case 1:
                a()
                fallthrough
                dead()
            case 2:
                b()
                fallthrough
            default:
                c()
            }
            after()
        }
    """)
    edges = flow(chain)
    assert {("a()", "b()", None), ("b()", "c()", None), ("c()", "after()", None)} <= edges
    assert ("a()", "after()", None) not in edges
    assert not any(tgt == "dead()" for _, tgt, _ in edges)

    empty = chart("""
        package p
        func f(x int) {
            switch x {
            case 1:
                fallthrough
            case 2:
                a()
                fallthrough
            case 3:
            }
            after()
        }
    """)
    assert {
        ("switch x", "a()", "case 1"),
        ("switch x", "a()", "case 2"),
        ("a()", "after()", None),
        ("switch x", "after()", "case 3"),
    } <= flow(empty)

    default_first = chart("""
        package p
        func f(x int) {
            switch x {
            default:
                a()
                fallthrough
            case 1:
                b()
            }
        }
    """)
    assert {
        ("switch x", "a()", "default"),
        ("a()", "b()", None),
        ("switch x", "b()", "case 1"),
    } <= flow(default_first)


def test_fallthrough_from_inside_if_arm():
    c = chart("""
        package p
        func f(x int, cond bool) {
            switch x {
            case 1:
                if cond {
                    a()
                    fallthrough
                }
                b()
            case 2:
                c()
            }
        }
    """)
    edges = flow(c)
    assert ("a()", "c()", None) in edges
    assert ("b()", "end", None) in edges
    assert ("if cond", "b()", "False") in edges


@pytest.mark.parametrize(
    "body",
    [
        "fallthrough",
        "switch x { case 1: fallthrough }",
        "switch x { case 1: for { fallthrough }; case 2: a() }",
        "switch x.(type) { case int: fallthrough; case string: a() }",
        "select { case <-ch: fallthrough; default: a() }",
    ],
)
def test_stray_fallthrough_raises_and_skips_function(body: str):
    src = f"package p\nfunc f(x any, ch chan int) {{\n    {body}\n}}\n"
    with pytest.raises(StrayLoopTransfer) as exc:
        chart(src)
    assert exc.value.kind == "fallthrough"

    result = GoFrontend().parse(src.encode(), "t.go", ChartOptions())
    assert result.document.functions == []
    assert result.warnings[0].qualname == "f"


def test_type_switch_with_alias_without_alias_and_init():
    c = chart("""
        package p
        func f(x any) {
            switch v := x.(type) {
            case int:
                a(v)
            case string, []byte:
                b(v)
            default:
                c()
            }
            after()
        }
    """)
    assert_graph_integrity(c)
    assert {
        ("switch v := x.(type)", "a(v)", "case int"),
        ("switch v := x.(type)", "b(v)", "case string, []byte"),
        ("switch v := x.(type)", "c()", "default"),
        ("a(v)", "after()", None),
    } <= flow(c)

    bare = chart("""
        package p
        func f(x any) {
            switch y := get(); v := y.(type) {
            case nil:
                a(v)
            }
            switch x.(type) {
            case int:
                b()
            }
        }
    """)
    assert {
        ("func f(x any)", "y := get()", None),
        ("y := get()", "switch v := y.(type)", None),
        ("switch v := y.(type)", "a(v)", "case nil"),
        ("switch v := y.(type)", "switch x.(type)", "default"),
        ("switch x.(type)", "b()", "case int"),
        ("switch x.(type)", "end", "default"),
    } <= flow(bare)


def test_type_switch_break_and_shadowed_panic():
    c = chart("""
        package p
        func f(x any) {
            for {
                switch panic := x.(type) {
                case func(string):
                    panic("ok")
                    afterPanic()
                    break
                }
                afterSwitch()
            }
        }
    """)
    edges = flow(c)
    assert ('panic("ok")', "afterPanic()", None) in edges
    assert ("afterPanic()", "afterSwitch()", None) in edges
    assert ("afterSwitch()", "for", None) in edges

    init_shadow = chart("""
        package p
        func f(x any) {
            switch panic := get(); x.(type) {
            case int:
                panic("ok")
                afterPanic()
            }
        }
    """)
    assert ('panic("ok")', "afterPanic()", None) in flow(init_shadow)


def test_select_with_and_without_default_and_empty_select():
    with_default = chart("""
        package p
        func f(ch chan int, done chan struct{}) {
            select {
            case v := <-ch:
                a(v)
            case ch <- 1:
                b()
            case <-done:
            default:
                d()
            }
            after()
        }
    """)
    assert_graph_integrity(with_default)
    assert {
        ("select", "a(v)", "case v := <-ch"),
        ("select", "b()", "case ch <- 1"),
        ("select", "after()", "case <-done"),
        ("select", "d()", "default"),
        ("a(v)", "after()", None),
    } <= flow(with_default)

    no_default = chart("""
        package p
        func f(ch chan int) {
            select {
            case v := <-ch:
                a(v)
            }
            after()
        }
    """)
    assert ("select", "after()", "default") not in flow(no_default)

    empty = chart("package p\nfunc f() {\n    select {}\n    dead()\n}\n")
    edges = flow(empty)
    assert not any(src == "select" for src, _, _ in edges)
    assert not any(tgt == "dead()" for _, tgt, _ in edges)


def test_select_break_and_shadowed_panic():
    c = chart("""
        package p
        func f(ch chan func(string)) {
            for {
                select {
                case panic := <-ch:
                    panic("ok")
                    afterPanic()
                    break
                default:
                    idle()
                }
                afterSelect()
            }
        }
    """)
    edges = flow(c)
    assert ('panic("ok")', "afterPanic()", None) in edges
    assert ("afterPanic()", "afterSelect()", None) in edges
    assert ("afterSelect()", "for", None) in edges
    node = next(n for n in c.nodes if n.label == 'panic("ok")')
    assert node.kind is NodeKind.PROCESS


def test_labeled_for_switch_select_and_transfers():
    c = chart("""
        package p
        func f(ch chan int) {
        Outer:
            for i := 0; i < 10; i++ {
            Inner:
                switch i {
                case 1:
                    break Inner
                case 2:
                    break Outer
                case 3:
                    continue Outer
                }
                afterSwitch()
            }
            afterLoop()
        }
    """)
    assert_graph_integrity(c)
    edges = flow(c)
    assert ("switch i", "afterSwitch()", "case 1") in edges
    assert ("switch i", "afterLoop()", "case 2") in edges
    assert ("switch i", "for i := 0; i < 10; i++", "case 3") in edges

    target_branch = chart("""
        package p
        func f(x int, ch chan int) {
        Sw:
            switch n := init(); x {
            case 1:
                for {
                    break Sw
                }
            }
            afterSw()
        Sel:
            select {
            case <-ch:
                for {
                    break Sel
                }
            }
            afterSel()
        }
    """)
    assert {
        ("for", "afterSw()", "True"),
        ("for", "afterSel()", "True"),
    } <= flow(target_branch)


def test_labeled_type_switch_goto_trailing_and_invalid_labels():
    ts = chart("""
        package p
        func f(x any) {
        TS:
            switch x.(type) {
            case int:
                for {
                    break TS
                }
            }
        Retry:
            work()
            goto Retry
        L:
            panic := noop
            panic("ok")
            afterPanic()
        End:
        }
    """)
    assert_graph_integrity(ts)
    edges = flow(ts)
    assert ("for", "work()", "True") in edges
    assert ("work()", "goto Retry", None) in edges
    assert ('panic("ok")', "afterPanic()", None) in edges

    for bad in ("break Unknown", "Sw: switch x { case 1: continue Sw }"):
        src = f"package p\nfunc f(x int) {{\n    {bad}\n}}\n"
        with pytest.raises(StrayLoopTransfer):
            chart(src)
        result = GoFrontend().parse(src.encode(), "t.go", ChartOptions())
        assert result.document.functions == []
        assert result.warnings[0].qualname == "f"
