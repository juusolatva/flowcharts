"""Graph invariants over a corpus of nested control-flow shapes (try/finally inside loops etc.)."""

import textwrap
from pathlib import Path

import pytest
from conftest import assert_graph_integrity

from pyflowcharts.backends.dot import to_dot
from pyflowcharts.backends.mermaid import to_mermaid
from pyflowcharts.frontends.go import GoFrontend
from pyflowcharts.frontends.python import PythonFrontend
from pyflowcharts.ir import ChartOptions
from pyflowcharts.serialize import from_json, to_json

CORPUS = {
    "nested_finally_breaks": """
        def f():
            for i in x:
                try:
                    break
                finally:
                    for k in y:
                        try:
                            break
                        finally:
                            w()
    """,
    "finally_in_finally_continue": """
        def f():
            while c:
                try:
                    try:
                        continue
                    finally:
                        a()
                finally:
                    try:
                        b()
                    finally:
                        if d:
                            continue
    """,
    "break_in_try_else": """
        def f():
            for i in x:
                try:
                    a()
                except E:
                    continue
                else:
                    break
                finally:
                    b()
    """,
    "return_and_raise_through_nested_finally": """
        def f():
            try:
                try:
                    if a:
                        return 1
                    raise E
                except E:
                    raise
                finally:
                    c1()
            except F:
                return 2
            finally:
                c2()
    """,
    "return_in_loop_in_try_finally_in_loop": """
        def f():
            while a:
                try:
                    for i in x:
                        if i:
                            return i
                        if j:
                            break
                        continue
                finally:
                    c()
    """,
    "nested_def_in_finally_copy": """
        def f():
            for i in x:
                try:
                    if i:
                        break
                    continue
                finally:
                    def g():
                        return 1
                    match i:
                        case 1:
                            h()
    """,
}


GO_CORPUS = {
    "if_else_if_initializers": """
        package main
        func f() {
            if a := load(); a > 0 {
                if b := check(a); b {
                    handle(a)
                }
            } else if c := fallback(); c != 0 {
                use(c)
            } else {
                panic("bad")
            }
        }
    """,
    "nested_for_break_continue": """
        package main
        func f(grid [][]int) {
            for _, row := range grid {
                for i := 0; i < len(row); i++ {
                    if row[i] < 0 {
                        continue
                    }
                    if row[i] == 0 {
                        break
                    }
                    defer record(row[i])
                }
            }
        }
    """,
    "methods_and_duplicate_init": """
        package main
        func init() { setupA() }
        func init() { setupB() }
        func (s *Srv[T]) Handle(x T) error {
            for {
                if ready() {
                    return nil
                }
            }
        }
    """,
    "switch_select_labels_and_goto": """
        package main
        func dispatch(x any, ch chan int) {
        Outer:
            for i := 0; i < 3; i++ {
                switch n := i; n {
                case 0:
                    a()
                    fallthrough
                case 1:
                    b()
                default:
                    continue Outer
                }
                switch v := x.(type) {
                case int:
                    use(v)
                case string, []byte:
                    break Outer
                }
                select {
                case m := <-ch:
                    use(m)
                default:
                    goto Done
                }
            }
        Done:
            select {}
        }
    """,
}


@pytest.mark.parametrize("name", sorted(CORPUS))
def test_corpus_graph_integrity(name):
    src = textwrap.dedent(CORPUS[name]).encode()
    for chart in PythonFrontend().parse(src, f"{name}.py", ChartOptions()).document.functions:
        assert_graph_integrity(chart)


@pytest.mark.parametrize("name", sorted(GO_CORPUS))
def test_go_corpus_graph_integrity(name):
    src = textwrap.dedent(GO_CORPUS[name]).encode()
    for chart in GoFrontend().parse(src, f"{name}.go", ChartOptions()).document.functions:
        assert_graph_integrity(chart)


def test_go_sample_fixture_graph_integrity():
    path = Path(__file__).parent / "fixtures" / "sample.go"
    result = GoFrontend().parse(path.read_bytes(), str(path), ChartOptions())
    assert result.warnings == ()
    doc = result.document
    assert len(doc.functions) == 5
    assert from_json(to_json(doc)) == doc
    for chart in doc.functions:
        assert_graph_integrity(chart)
        assert to_dot(chart)
        assert to_mermaid(chart)
