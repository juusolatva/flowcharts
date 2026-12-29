"""Tests for Go package naming, imports, call extraction, and multi-file linking."""

import textwrap
from pathlib import PurePosixPath

import pytest

from flowcharts.calls import link, resolved_edges
from flowcharts.frontends.base import MAX_CANDIDATES, MAX_NAME
from flowcharts.frontends.go import GoFrontend
from flowcharts.frontends.go.calls import package_module_name
from flowcharts.frontends.go.imports import import_candidates, parse_imports
from flowcharts.frontends.go.source import Source
from flowcharts.ir import CallRef, ChartOptions, Document


def parse_go(src: str, key: str | None = None, **opts) -> Document:
    path = f"{key}.go" if key is not None else "t.go"
    pure_key = PurePosixPath(key) if key is not None else None
    return (
        GoFrontend()
        .parse(textwrap.dedent(src).encode(), path, ChartOptions(**opts), pure_key)
        .document
    )


def fn(doc: Document, qualname: str):
    return next(c for c in doc.functions if c.qualname == qualname)


def owned(chart) -> list[tuple[str, str]]:
    label = {n.id: n.label for n in chart.nodes}
    return [(label[c.node], c.text) for c in chart.calls]


def candidates_of(chart) -> list[tuple[str, list[tuple[str, str]]]]:
    return [(c.text, [(r.module, r.qualname) for r in c.candidates]) for c in chart.calls]


@pytest.mark.parametrize(
    ("pkg", "key", "expected"),
    [
        ("main", "main", "./main"),
        ("auth", "login", "./auth"),
        ("", "standalone", "standalone"),
        ("auth", "internal/auth/login", "internal/auth"),
        ("main", "cmd/a/main", "cmd/a"),
        ("main", "cmd/b/main", "cmd/b"),
        ("auth_test", "internal/auth/login_test", "internal/auth (auth_test)"),
        ("auth_test", "auth/login_test", "auth (auth_test)"),
        ("cafe\u0301", "cafe\u0301/m", "caf\u00e9"),
    ],
)
def test_package_module_name(pkg: str, key: str, expected: str):
    header = f"package {pkg}\n" if pkg else ""
    src = Source.from_bytes(header.encode(), f"{key}.go")
    assert package_module_name(src.tree.root_node, f"{key}.go", PurePosixPath(key)) == expected


def test_parse_imports_and_suffix_candidates():
    src = Source.from_bytes(
        textwrap.dedent("""
            package app

            import "fmt"
            import (
                "github.com/org/repo/internal/db"
                a "github.com/org/repo/internal/auth"
                _ "net/http/pprof"
                . "github.com/org/repo/dsl"
                `strings`
                "github.com/org/repo/pkg/v2"
            )
        """).encode(),
        "app.go",
    )
    assert parse_imports(src.tree.root_node) == {
        "fmt": ["fmt"],
        "db": ["github.com/org/repo/internal/db"],
        "a": ["github.com/org/repo/internal/auth"],
        "strings": ["strings"],
        "pkg": ["github.com/org/repo/pkg/v2"],
    }
    assert import_candidates(["github.com/org/repo/internal/auth"], "Login") == [
        CallRef("github.com/org/repo/internal/auth", "Login"),
        CallRef("org/repo/internal/auth", "Login"),
        CallRef("repo/internal/auth", "Login"),
        CallRef("internal/auth", "Login"),
        CallRef("auth", "Login"),
        CallRef("./auth", "Login"),
    ]


def test_statement_call_ownership_and_generic_assignment():
    doc = parse_go(
        """
        package app
        func f(x any, ch chan int, a []int) {
            r := Fn[int](x)
            a[idx()]++
            if n := load(); ok(n) {
            } else if other() {
            }
            for i := 0; more(i); i++ {
            }
            for _, v := range rows() {
            }
            switch s := makeS(); tag(s) {
            case matchCase():
            }
            switch typeVal().(type) {
            case int:
            }
            select {
            case ch <- sendVal():
            }
            defer closeIt()
            go runBg()
            panic(errMsg())
            return done()
        }
        """,
        "app",
    )
    assert owned(fn(doc, "f")) == [
        ("r := Fn[int](x)", "Fn"),
        ("a[idx()]++", "idx"),
        ("n := load()", "load"),
        ("if ok(n)", "ok"),
        ("if other()", "other"),
        ("for i := 0; more(i); i++", "more"),
        ("for _, v := range rows()", "rows"),
        ("s := makeS()", "makeS"),
        ("switch tag(s)", "tag"),
        ("switch tag(s)", "matchCase"),
        ("switch typeVal().(type)", "typeVal"),
        ("select", "sendVal"),
        ("defer closeIt()", "closeIt"),
        ("go runBg()", "runBg"),
        ("panic(errMsg())", "panic"),
        ("panic(errMsg())", "errMsg"),
        ("return done()", "done"),
    ]


def test_preorder_nested_calls_and_func_literal_skip():
    doc = parse_go(
        """
        package app
        func f() {
            panic(msg(a().b()))
            func(x int) { inner() }(getArg())
            _ = func() { hidden() }
        }
        """,
        "app",
    )
    assert [t for _, t in owned(fn(doc, "f"))] == ["panic", "msg", "a().b", "a", "getArg"]


def test_receiver_and_parameter_shadowing():
    doc = parse_go(
        """
        package auth
        import "example.com/db"

        func (s *Srv) Handle(helper func(), db int) {
            s.verify()
            helper()
            db.Query()
            pkgFn()
        }
        func (b Box[T]) Run() {
            b.step()
        }
        func (*Srv) Unnamed() {
            pkgFn()
        }
        """,
        "auth/srv",
    )
    assert candidates_of(fn(doc, "Srv.Handle")) == [
        ("s.verify", [("auth", "Srv.verify")]),
        ("helper", []),
        ("db.Query", []),
        ("pkgFn", [("auth", "pkgFn")]),
    ]
    assert candidates_of(fn(doc, "Box.Run")) == [("b.step", [("auth", "Box.step")])]
    assert candidates_of(fn(doc, "Srv.Unnamed")) == [("pkgFn", [("auth", "pkgFn")])]


def test_receiver_shadows_package_function_and_import():
    doc = parse_go(
        """
        package auth
        import "example.com/s"

        func (s *Srv) Call() {
            s.helper()
            s()
        }
        """,
        "auth/srv",
    )
    assert candidates_of(fn(doc, "Srv.Call")) == [
        ("s.helper", [("auth", "Srv.helper")]),
        ("s", []),
    ]


def test_generic_calls_and_non_generic_type_conversion():
    doc = parse_go(
        """
        package app
        import "example.com/db"

        func f(x int, s string) {
            Fn[int]()
            Fn[int](x)
            Fn[int](x, 2)
            db.Fetch[User](x)
            db.Fetch[User, error](x, 2)
            _ = []byte(s)
        }
        """,
        "app",
    )
    assert candidates_of(fn(doc, "f")) == [
        ("Fn", [("./app", "Fn")]),
        ("Fn", [("./app", "Fn")]),
        ("Fn", [("./app", "Fn")]),
        (
            "db.Fetch",
            [
                ("example.com/db", "Fetch"),
                ("db", "Fetch"),
                ("./db", "Fetch"),
            ],
        ),
        (
            "db.Fetch",
            [
                ("example.com/db", "Fetch"),
                ("db", "Fetch"),
                ("./db", "Fetch"),
            ],
        ),
    ]


def test_multi_file_same_package_and_cross_package_linking():
    main_doc = parse_go(
        """
        package main
        import "github.com/org/repo/internal/auth"

        func main() {
            auth.Login()
        }
        """,
        "cmd/app/main",
    )
    login_doc = parse_go(
        """
        package auth
        func Login() {
            signToken()
            var s *Srv
            s.Verify()
        }
        func (s *Srv) CallVerify() {
            s.Verify()
        }
        """,
        "internal/auth/login",
    )
    token_doc = parse_go(
        """
        package auth
        func signToken() {}
        func (s *Srv) Verify() {}
        """,
        "internal/auth/token",
    )
    linked = link([main_doc, login_doc, token_doc])
    assert resolved_edges(linked) == [
        ((0, "main"), (1, "Login")),
        ((1, "Login"), (2, "signToken")),
        ((1, "Srv.CallVerify"), (2, "Srv.Verify")),
    ]


def test_external_test_package_isolation():
    impl = parse_go("package auth\nfunc Login() {}\nfunc signToken() {}\n", "internal/auth/login")
    test_doc = parse_go(
        """
        package auth_test
        import "github.com/org/repo/internal/auth"

        func TestLogin() {
            auth.Login()
            signToken()
        }
        """,
        "internal/auth/login_test",
    )
    linked = link([impl, test_doc])
    assert test_doc.module_name == "internal/auth (auth_test)"
    assert resolved_edges(linked) == [((1, "TestLogin"), (0, "Login"))]


def test_separate_external_test_packages_stay_distinct():
    t1 = parse_go(
        "package api_test\nfunc TestA() { helper() }\nfunc helper() {}\n", "api/v1/a_test"
    )
    t2 = parse_go(
        "package api_test\nfunc TestB() { helper() }\nfunc helper() {}\n", "api/v2/b_test"
    )
    assert t1.module_name == "api/v1 (api_test)"
    assert t2.module_name == "api/v2 (api_test)"
    linked = link([t1, t2])
    assert resolved_edges(linked) == [
        ((0, "TestA"), (0, "helper")),
        ((1, "TestB"), (1, "helper")),
    ]


def test_root_package_distinct_from_child_and_importable():
    root = parse_go("package auth\nfunc Root() { Helper() }\nfunc Helper() {}\n", "root")
    child = parse_go("package auth\nfunc Child() { Helper() }\nfunc Helper() {}\n", "auth/extra")
    assert root.module_name == "./auth"
    assert child.module_name == "auth"
    assert resolved_edges(link([root, child])) == [
        ((0, "Root"), (0, "Helper")),
        ((1, "Child"), (1, "Helper")),
    ]
    lib = parse_go("package mylib\nfunc Ping() {}\n", "mylib")
    sub = parse_go(
        'package main\nimport "github.com/org/mylib"\nfunc main() { mylib.Ping() }\n',
        "cmd/tool/main",
    )
    assert resolved_edges(link([lib, sub])) == [((1, "main"), (0, "Ping"))]


def test_type_parameters_shadow_package_functions():
    doc = parse_go(
        """
        package app
        func T(x int) int { return x }
        func F[T ~int](x int) { _ = T(x) }
        func (b *Box[T]) M(x int) { _ = T(x) }
        """,
        "app",
    )
    assert candidates_of(fn(doc, "F")) == [("T", [])]
    assert candidates_of(fn(doc, "Box.M")) == [("T", [])]


def test_escaped_interpreted_import_and_raw_import():
    auth = parse_go("package auth\nfunc Login() {}\n", "internal/auth/login")
    caller = parse_go(
        """
        package main
        import (
            a "example.com/internal/\\x61uth"
            u "example.com/internal/\\141\\u0075th"
            r `example.com/internal/\\x61uth`
        )
        func main() {
            a.Login()
            u.Login()
            r.Login()
        }
        """,
        "cmd/app/main",
    )
    linked = link([auth, caller])
    assert resolved_edges(linked) == [((1, "main"), (0, "Login"))]
    calls = fn(linked[1], "main").calls
    target = CallRef("internal/auth", "Login")
    assert [(c.text, c.target) for c in calls] == [
        ("a.Login", target),
        ("u.Login", target),
        ("r.Login", None),
    ]
    assert candidates_of(fn(caller, "main"))[2] == (
        "r.Login",
        [
            ("example.com/internal/\\x61uth", "Login"),
            ("internal/\\x61uth", "Login"),
            ("\\x61uth", "Login"),
            ("./\\x61uth", "Login"),
        ],
    )


def test_candidates_through_an_import_are_limited():
    path = "/".join(f"d{i}" for i in range(50))
    refs = import_candidates([path], "F")
    assert len(refs) == MAX_CANDIDATES
    assert refs[0] == CallRef(path, "F")  # the longest suffixes are kept
    assert len(import_candidates([f"a{i}/b" for i in range(50)], "F")) == MAX_CANDIDATES


def test_overlong_import_paths_are_not_resolved():
    longest = "a/" * (MAX_NAME // 2 - 1) + "bc"
    doc = parse_go(
        f'package m\nimport x "{longest}"\nimport y "{longest}d"\nfunc f() {{ x.F(); y.F() }}'
    )
    x, y = candidates_of(fn(doc, "f"))
    assert x[1][0] == (longest, "F")
    assert y == ("y.F", [])


def test_overlong_names_called_on_an_import_are_not_resolved():
    assert import_candidates(["pkg"], "F" * MAX_NAME)
    assert import_candidates(["pkg"], "F" * (MAX_NAME + 1)) == []
