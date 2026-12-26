import textwrap

from pyflowcharts.frontends.go.discovery import find_functions
from pyflowcharts.frontends.go.source import Source
from pyflowcharts.frontends.go.validate import OUTSIDE, Validation, validate


def check(text: str) -> Validation:
    s = Source.from_bytes(textwrap.dedent(text).encode(), "t.go")
    return validate(s, find_functions(s.tree.root_node), "t.go")


def test_clean_file():
    assert check("package main\nfunc f() { return }\n") == Validation({}, None)


def test_broken_function_skipped_and_neighbors_charted():
    v = check("""
        package main

        func good() { work() }

        func broken() {
            x :=
        }

        func alsoGood() { work() }
    """)
    assert list(v.skipped) == ["broken"]
    assert v.skipped["broken"].line == 7
    assert v.skipped["broken"].qualname == "broken"
    assert v.skipped["broken"].message == "syntax error in 'broken'; function skipped"
    assert v.outside is None


def test_broken_method_skipped_by_qualname():
    v = check("""
        package main

        func (s *Srv) Ok() {}
        func (s *Srv) Broken() {
            y := +
        }
    """)
    assert list(v.skipped) == ["Srv.Broken"]
    assert v.skipped["Srv.Broken"].message == "syntax error in 'Srv.Broken'; function skipped"
    assert v.outside is None


def test_top_level_error_outside_functions():
    v = check("""
        package main

        var = = 1
        func good() { work() }
    """)
    assert v.skipped == {}
    assert v.outside is not None
    assert v.outside.line == 4
    assert v.outside.qualname is None
    assert v.outside.message == OUTSIDE


def test_unrecoverable_header_reported_as_outside():
    v = check("""
        package main

        func { }
        func good() {}
    """)
    assert v.skipped == {}
    assert v.outside is not None
    assert v.outside.line == 4
    assert v.outside.qualname is None
    assert v.outside.message == OUTSIDE


def test_both_outside_error_and_broken_function():
    v = check("""
        package main

        var = = 1
        func bad() {
            x :=
        }
        func good() {}
    """)
    assert v.outside is not None
    assert v.outside.line == 4
    assert list(v.skipped) == ["bad"]
    assert v.skipped["bad"].line == 6
