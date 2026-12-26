import textwrap

import pytest
from conftest import flow

from pyflowcharts.cfg.builder import StrayLoopTransfer, build_chart
from pyflowcharts.frontends.go.discovery import find_functions
from pyflowcharts.frontends.go.source import Source
from pyflowcharts.frontends.go.statements import convert_body, signature_label
from pyflowcharts.ir import ChartOptions, FunctionChart, NodeKind


def chart(text: str, qualname: str | None = None, **opts) -> FunctionChart:
    src = Source.from_bytes(textwrap.dedent(text).encode(), "t.go")
    funcs = find_functions(src.tree.root_node)
    found = funcs[0] if qualname is None else next(f for f in funcs if f.qualname == qualname)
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


def test_signature_labels():
    c = chart("package p\nfunc f(a, b int) error { return nil }\n")
    assert c.nodes[0].label == "func f(a, b int) error"

    g = chart("package p\nfunc Map[T any](xs []T) []T { return xs }\n")
    assert g.nodes[0].label == "func Map[T any](xs []T) []T"

    m = chart("package p\nfunc (s *Srv) Handle(x int) error { return nil }\n")
    assert m.nodes[0].label == "func (s *Srv) Handle(x int) error"

    h_fn = chart("package p\nfunc f(a int) error { return nil }\n", show_parameters=False)
    assert h_fn.nodes[0].label == "func f(...)"

    h_m = chart(
        "package p\nfunc (s *Srv) Handle(x int) error { return nil }\n",
        show_parameters=False,
    )
    assert h_m.nodes[0].label == "func (s *Srv) Handle(...)"

    h_gen = chart(
        "package p\nfunc Map[T any](xs []T) []T { return xs }\n",
        show_parameters=False,
    )
    assert h_gen.nodes[0].label == "func Map[T any](...)"


def test_sequential_empty_nested_block_and_empty_stmt():
    assert flow(chart("package p\nfunc f() {}\n")) == {("func f()", "end", None)}
    c = chart("""
        package p
        func f() {
            a()
            {
                b()
                ;
            }
            c()
        }
    """)
    assert flow(c) == {
        ("func f()", "a()", None),
        ("a()", "b()", None),
        ("b()", "c()", None),
        ("c()", "end", None),
    }


def test_assignments_and_declarations_hidden_rule():
    src = """
        package p
        func f() {
            x := 1
            x = 2
            x += 1
            i++
            i--
            var a int
            var b = 1
            const k = 1
            y := g()
            y = h()
            y += m()
            var z = n()
            var (
                u = 1
                v = q()
            )
            a_slice[side()] = 1
            fn := func() { inner() }
            res := func() int { return 1 }()
            type Local struct { x int }
            const (
                c1 = 1
                c2 = r()
            )
        }
    """
    shown = labels(chart(src))
    for expected in (
        "y := g()",
        "y = h()",
        "y += m()",
        "var z = n()",
        "res := func() int { return 1 }()",
        "type Local struct { x int }",
    ):
        assert expected in shown
    assert any(lbl.startswith("var (") for lbl in shown)
    assert any(lbl.startswith("const (") for lbl in shown)
    for hidden in (
        "x := 1",
        "x = 2",
        "x += 1",
        "i++",
        "i--",
        "var a int",
        "var b = 1",
        "const k = 1",
        "a_slice[side()] = 1",
        "fn := func() { inner() }",
    ):
        assert hidden not in shown

    all_shown = labels(chart(src, show_variables=True))
    for var_lbl in (
        "x := 1",
        "x = 2",
        "x += 1",
        "i++",
        "i--",
        "var a int",
        "var b = 1",
        "const k = 1",
        "a_slice[side()] = 1",
        "fn := func() { inner() }",
    ):
        assert var_lbl in all_shown


def test_hidden_only_block_is_revealed():
    c = chart("""
        package p
        func f(cond bool) {
            if cond {
                x := 1
                x += 2
            }
            done()
        }
    """)
    assert {
        ("if cond", "x := 1", "True"),
        ("x := 1", "x += 2", None),
        ("x += 2", "done()", None),
        ("if cond", "done()", "False"),
    } <= flow(c)


def test_if_else_and_else_if_chains():
    c1 = chart("package p\nfunc f(cond bool) {\n    if cond {\n        a()\n    }\n}\n")
    assert flow(c1) == {
        ("func f(cond bool)", "if cond", None),
        ("if cond", "a()", "True"),
        ("a()", "end", None),
        ("if cond", "end", "False"),
    }

    c2 = chart("""
        package p
        func f(c1, c2 bool) {
            if c1 {
                a()
            } else if c2 {
                b()
            } else {
                c()
            }
        }
    """)
    assert flow(c2) == {
        ("func f(c1, c2 bool)", "if c1", None),
        ("if c1", "a()", "True"),
        ("if c1", "if c2", "False"),
        ("if c2", "b()", "True"),
        ("if c2", "c()", "False"),
        ("a()", "end", None),
        ("b()", "end", None),
        ("c()", "end", None),
    }


def test_if_with_initializers():
    c = chart("""
        package p
        func f() {
            if x := g(); x > 0 {
                a()
            } else if y := h(); y > 0 {
                b()
            } else {
                c()
            }
        }
    """)
    assert flow(c) == {
        ("func f()", "x := g()", None),
        ("x := g()", "if x > 0", None),
        ("if x > 0", "a()", "True"),
        ("if x > 0", "y := h()", "False"),
        ("y := h()", "if y > 0", None),
        ("if y > 0", "b()", "True"),
        ("if y > 0", "c()", "False"),
        ("a()", "end", None),
        ("b()", "end", None),
        ("c()", "end", None),
    }
    ids = [n.id for n in c.nodes]
    assert len(ids) == len(set(ids))

    hidden_init = chart("""
        package p
        func f() {
            if x := 0; x > 0 {
                a()
            }
        }
    """)
    assert "x := 0" not in labels(hidden_init)
    assert "x := 0" in labels(
        chart(
            """
        package p
        func f() {
            if x := 0; x > 0 {
                a()
            }
        }
    """,
            show_variables=True,
        )
    )


def test_for_c_style_and_condition_loops():
    c_style = chart("""
        package p
        func f(n int) {
            for i := 0; i < n; i++ {
                work(i)
            }
            after()
        }
    """)
    assert flow(c_style) == {
        ("func f(n int)", "for i := 0; i < n; i++", None),
        ("for i := 0; i < n; i++", "work(i)", "True"),
        ("work(i)", "for i := 0; i < n; i++", None),
        ("for i := 0; i < n; i++", "after()", "False"),
        ("after()", "end", None),
    }

    no_cond = chart("""
        package p
        func f() {
            for i := 0; ; i++ {
                if done() {
                    break
                }
            }
            after()
        }
    """)
    assert flow(no_cond) == {
        ("func f()", "for i := 0; ; i++", None),
        ("for i := 0; ; i++", "if done()", "True"),
        ("if done()", "after()", "True"),
        ("if done()", "for i := 0; ; i++", "False"),
        ("after()", "end", None),
    }

    cond_only = chart("""
        package p
        func f(x int) {
            for x > 0 {
                step()
            }
            after()
        }
    """)
    assert ("for x > 0", "step()", "True") in flow(cond_only)
    assert ("for x > 0", "after()", "False") in flow(cond_only)


def test_for_infinite_and_range_loops():
    for header in ("for", "for true", "for (true)"):
        inf = chart(f"""
            package p
            func f() {{
                {header} {{
                    work()
                }}
            }}
        """)
        edges = flow(inf)
        assert (header, "work()", "True") in edges
        assert not any(lbl == "False" for _, _, lbl in edges)

    rng = chart("""
        package p
        func f(xs []int) {
            for k, v := range xs {
                use(k, v)
            }
            after()
        }
    """)
    assert flow(rng) == {
        ("func f(xs []int)", "for k, v := range xs", None),
        ("for k, v := range xs", "use(k, v)", "next"),
        ("use(k, v)", "for k, v := range xs", None),
        ("for k, v := range xs", "after()", "done"),
        ("after()", "end", None),
    }

    rng_bare = chart("""
        package p
        func f(xs []int) {
            for range xs {
                tick()
            }
        }
    """)
    assert ("for range xs", "tick()", "next") in flow(rng_bare)
    assert ("for range xs", "end", "done") in flow(rng_bare)


def test_inc_dec_hidden_unless_call():
    c = chart("""
        package p
        func f(a []int, p *Holder) {
            i++
            j--
            a[idx()]++
            p.get().x--
        }
    """)
    shown = labels(c)
    assert {"a[idx()]++", "p.get().x--"} <= shown
    assert not {"i++", "j--"} & shown


def test_nested_block_reveal_rule():
    c = chart("""
        package p
        func f() {
            {
                x := 1
                _ = x
            }
            println("done")
        }
    """)
    assert {"x := 1", "_ = x", 'println("done")'} <= labels(c)
    assert {
        ("func f()", "x := 1", None),
        ("x := 1", "_ = x", None),
        ("_ = x", 'println("done")', None),
    } <= flow(c)

    mixed = chart("""
        package p
        func f() {
            {
                x := 1
                work()
            }
            println("done")
        }
    """)
    assert "x := 1" not in labels(mixed)
    assert {"work()", 'println("done")'} <= labels(mixed)


def test_shadowed_panic_parameter_and_package_decl():
    param_panic = chart("""
        package p
        func f(panic func(string)) {
            panic("note")
            after()
        }
    """)
    node = next(n for n in param_panic.nodes if n.label == 'panic("note")')
    assert node.kind is NodeKind.PROCESS
    assert ('panic("note")', "after()", None) in flow(param_panic)

    pkg_panic = chart(
        """
        package p
        func panic(s string) {}
        func f() {
            panic("note")
            after()
        }
        """,
        qualname="f",
    )
    assert ('panic("note")', "after()", None) in flow(pkg_panic)

    scoped = chart("""
        package p
        func f() {
            {
                panic := noop
                panic("ok")
                inner()
            }
            panic("real")
            dead()
        }
    """)
    edges = flow(scoped)
    assert ('panic("ok")', "inner()", None) in edges
    assert ('panic("real")', "end", None) in edges
    assert not any(tgt == "dead()" for _, tgt, _ in edges)

    ranged = chart("""
        package p
        func f(fns []func(string)) {
            for _, panic := range fns {
                panic("x")
                after()
            }
        }
    """)
    assert ('panic("x")', "after()", None) in flow(ranged)


def test_shadowed_true_keeps_loop_exit():
    param_true = chart("""
        package p
        func f(true bool) {
            for true {
                work()
            }
            after()
        }
    """)
    assert ("for true", "after()", "False") in flow(param_true)

    local_true = chart("""
        package p
        func f() {
            true := cond()
            for true {
                work()
            }
            after()
        }
    """)
    assert ("for true", "after()", "False") in flow(local_true)

    init_true = chart("""
        package p
        func f() {
            for true := init(); true; step() {
                work()
            }
            after()
        }
    """)
    assert ("for true := init(); true; step()", "after()", "False") in flow(init_true)


def test_break_and_continue_inside_and_outside_loops():
    c = chart("""
        package p
        func f(xs []int) {
            for _, x := range xs {
                if x < 0 {
                    continue
                }
                if x == 0 {
                    break
                }
                use(x)
            }
            after()
        }
    """)
    edges = flow(c)
    assert ("if x < 0", "for _, x := range xs", "True") in edges
    assert ("if x == 0", "after()", "True") in edges
    assert ("use(x)", "for _, x := range xs", None) in edges

    with pytest.raises(StrayLoopTransfer) as exc_b:
        chart("package p\nfunc f() { break }\n")
    assert exc_b.value.kind == "break"

    with pytest.raises(StrayLoopTransfer) as exc_c:
        chart("package p\nfunc f() { continue }\n")
    assert exc_c.value.kind == "continue"


def test_return_panic_defer_go_send_and_unreachable():
    c_bare = chart("package p\nfunc f() { return }\n")
    assert ("return", "end", None) in flow(c_bare)

    c_multi = chart("package p\nfunc f() (int, error) { return 1, nil }\n")
    assert ("return 1, nil", "end", None) in flow(c_multi)

    c_hidden = chart("package p\nfunc f() int { return 42 }\n", show_returns=False)
    assert ("return", "end", None) in flow(c_hidden)

    c_panic = chart('package p\nfunc f() {\n    panic("boom")\n    dead()\n}\n')
    panic_node = next(n for n in c_panic.nodes if n.label == 'panic("boom")')
    assert panic_node.kind is NodeKind.RAISE
    assert ('panic("boom")', "end", None) in flow(c_panic)
    dead = next(n for n in c_panic.nodes if n.label == "dead()")
    assert all(e.target != dead.id for e in c_panic.edges)

    c_steps = chart("""
        package p
        func f(ch chan int) {
            defer close(ch)
            defer panic("later")
            go worker()
            go panic("async")
            ch <- 1
        }
    """)
    assert {
        "defer close(ch)",
        'defer panic("later")',
        "go worker()",
        'go panic("async")',
        "ch <- 1",
    } <= labels(c_steps)
    for n in c_steps.nodes:
        if n.label.startswith(("defer ", "go ")):
            assert n.kind is NodeKind.PROCESS
