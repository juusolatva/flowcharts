import pytest
from conftest import present

from pyflowcharts.frontends.base import SourceError
from pyflowcharts.frontends.go.source import Source, named


def src(text: str | bytes) -> Source:
    return Source.from_bytes(text if isinstance(text, bytes) else text.encode(), "t.go")


def first_stmt(text: str):
    """The first statement of the first function's body, with its source."""
    s = src(text)
    func = next(c for c in s.tree.root_node.children if c.type == "function_declaration")
    body = present(func.child_by_field_name("body"))
    stmt_list = next(c for c in body.children if c.type == "statement_list")
    return s, named(stmt_list)[0]


def test_utf8_and_bom():
    assert "café" in src('package p\nfunc f() { g("café", "漢") }\n').text
    s = src(b"\xef\xbb\xbfpackage p\nfunc f() {}\n")
    assert s.text.startswith("package p")
    assert s.location(s.tree.root_node.children[0]).column == 0


def test_crlf_and_cr_normalised():
    s = src(b"package p\r\nfunc f() {\r\n    g()\r\n}\r\n")
    assert "\r" not in s.text
    func = next(c for c in s.tree.root_node.children if c.type == "function_declaration")
    assert s.location(func).end_line == 4
    s_cr = src(b"package p\rfunc f() {}\r")
    assert "\r" not in s_cr.text
    assert len(s_cr.lines) == 3


def test_bad_sources_are_file_level_errors():
    for raw in (b"package p\x00\n", b"\xff\xfe\n"):
        with pytest.raises(SourceError):
            src(raw)


def test_source_text_strips_comments_and_joins_wrapped_code():
    s, node = first_stmt("package p\nfunc f() {\n    g(\n        1,  // note\n        0x2)\n}\n")
    assert s.source_text(node) == "g(1, 0x2)"
    s, node = first_stmt("package p\nfunc f() {\n    x := a /* mid */ +\n        b\n}\n")
    assert s.source_text(node) == "x := a + b"
    s, node = first_stmt("package p\nfunc f() {\n    (df\n     .Filter()\n     .Select())\n}\n")
    assert s.source_text(node) == "(df.Filter().Select())"


def test_strings_and_runes_are_verbatim():
    s, node = first_stmt("package p\nfunc f() {\n    g(\"a  b\", `line1\n  line2`, ' ')\n}\n")
    assert s.source_text(node) == "g(\"a  b\", `line1\n  line2`, ' ')"


def test_single_line_spacing_is_kept_as_written():
    s, node = first_stmt("package p\nfunc f() {\n    g(a,  b)\n}\n")
    assert s.source_text(node) == "g(a,  b)"


def test_locations_use_byte_columns_and_skip_trailing_comments():
    s = src('package p\nfunc f() {\n    s := "é"; g()\n    // trailing\n}\n')
    func = next(c for c in s.tree.root_node.children if c.type == "function_declaration")
    body = present(func.child_by_field_name("body"))
    stmt_list = next(c for c in body.children if c.type == "statement_list")
    g = named(stmt_list)[-1]
    assert (s.location(g).line, s.location(g).column) == (3, 15)
    assert s.location(func).end_line == 5


def test_location_skips_trailing_comment_inside_node():
    s = src("package p\nfunc f() {\n    g() // trailing\n}\n")
    func = next(c for c in s.tree.root_node.children if c.type == "function_declaration")
    body = present(func.child_by_field_name("body"))
    stmt_list = next(c for c in body.children if c.type == "statement_list")
    g = named(stmt_list)[0]
    assert s.location(g).end_line == 3
    assert s.location(g).end_column == 7


def test_named_skips_comments():
    s = src("package p\nfunc f() {\n    // c1\n    a()\n    /* c2 */\n    b()\n}\n")
    func = next(c for c in s.tree.root_node.children if c.type == "function_declaration")
    body = present(func.child_by_field_name("body"))
    stmt_list = next(c for c in body.children if c.type == "statement_list")
    assert [c.type for c in named(stmt_list)] == ["expression_statement", "expression_statement"]
