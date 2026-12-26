import textwrap

from pyflowcharts.frontends.go.discovery import find_functions, package_name, parameters, returns
from pyflowcharts.frontends.go.source import Source
from pyflowcharts.ir import Parameter, ParamKind


def found(text: str):
    s = Source.from_bytes(textwrap.dedent(text).encode(), "t.go")
    return s, find_functions(s.tree.root_node)


def test_functions_methods_and_source_order():
    _, fs = found("""
        package main

        func top() {}
        func (s Srv) Val() {}
        func (s *Srv) Ptr() {}
        func (*Srv) Unnamed() {}
        func (_ *Srv) Blank() {}
        func (s (*Srv)) Paren() {}
        func after() {}
    """)
    assert [(f.qualname, f.name, f.receiver_type, f.receiver_name) for f in fs] == [
        ("top", "top", None, None),
        ("Srv.Val", "Val", "Srv", "s"),
        ("Srv.Ptr", "Ptr", "Srv", "s"),
        ("Srv.Unnamed", "Unnamed", "Srv", None),
        ("Srv.Blank", "Blank", "Srv", None),
        ("Srv.Paren", "Paren", "Srv", "s"),
        ("after", "after", None, None),
    ]


def test_generic_functions_and_receivers():
    _, fs = found("""
        package main

        func Map[T any, U any](xs []T, f func(T) U) []U { return nil }
        func (b *Box[T]) Get() T { var z T; return z }
        func (m *Map[K, V]) Put(k K, v V) {}
    """)
    assert [(f.qualname, f.name, f.receiver_type) for f in fs] == [
        ("Map", "Map", None),
        ("Box.Get", "Get", "Box"),
        ("Map.Put", "Put", "Map"),
    ]


def test_duplicate_init_and_same_line_collision():
    _, fs = found("""
        package main

        func init() {}
        func init() {}
        func init() {}
        func dup() {}; func dup() {}
    """)
    assert [f.qualname for f in fs] == ["init", "init@L5", "init@L6", "dup", "dup@L7"]


def test_triple_same_line_collision():
    _, fs = found("package p\nfunc d() {}; func d() {}; func d() {}\n")
    assert [f.qualname for f in fs] == ["d", "d@L2", "d@L2C26"]


def test_bodyless_valid_decl_skipped_but_broken_kept():
    _, fs = found("""
        package main

        func Extern(x int)
        func (s *Srv) Proto() error
        func broken(
    """)
    assert [f.qualname for f in fs] == ["broken"]


def test_unnamed_broken_func_not_discovered():
    _, fs = found("""
        package main

        func () {}
        func good() {}
    """)
    assert [f.qualname for f in fs] == ["good"]


def test_functions_after_top_level_error_still_discovered():
    _, fs = found("package p\nvar = = 1\nfunc good() { work() }\n")
    assert [f.qualname for f in fs] == ["good"]


def test_parameters_grouped_unnamed_and_variadic():
    s, fs = found("""
        package main

        func f(a, b int, c string, int, string, xs ...string, ...int) {}
        func (s *Srv) m(x int) {}
        func empty() {}
    """)
    P, K = Parameter, ParamKind
    assert parameters(fs[0].node, s) == [
        P("a", "int", None, K.POSITIONAL_ONLY),
        P("b", "int", None, K.POSITIONAL_ONLY),
        P("c", "string", None, K.POSITIONAL_ONLY),
        P("", "int", None, K.POSITIONAL_ONLY),
        P("", "string", None, K.POSITIONAL_ONLY),
        P("xs", "string", None, K.VAR_POSITIONAL),
        P("", "int", None, K.VAR_POSITIONAL),
    ]
    assert parameters(fs[1].node, s) == [P("x", "int", None, K.POSITIONAL_ONLY)]
    assert parameters(fs[2].node, s) == []


def test_returns_single_multi_and_named():
    s, fs = found("""
        package main

        func none() {}
        func single() error { return nil }
        func multi() (int, error) { return 0, nil }
        func named() (n int, err error) { return 0, nil }
    """)
    assert [returns(f.node, s) for f in fs] == [
        None,
        "error",
        "(int, error)",
        "(n int, err error)",
    ]


def test_package_name():
    s, _ = found("package auth\nfunc f() {}\n")
    assert package_name(s.tree.root_node) == "auth"
    s_empty, _ = found("func f() {}\n")
    assert package_name(s_empty.tree.root_node) is None
