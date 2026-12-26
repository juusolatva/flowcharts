from pathlib import Path, PurePosixPath

from pyflowcharts.inputs import Input
from pyflowcharts.ir import ChartOptions
from pyflowcharts.pipeline import parse_all


def item(path: Path, key: str) -> Input:
    return Input(path, PurePosixPath(key), explicit=True)


def test_parse_all_links_across_files(tmp_path):
    (tmp_path / "a.py").write_text("from b import g\n\ndef f():\n    g()\n")
    (tmp_path / "b.py").write_text("def g():\n    pass\n")
    parsed = parse_all([item(tmp_path / "a.py", "a"), item(tmp_path / "b.py", "b")], ChartOptions())
    call = parsed.results[0][1].document.functions[0].calls[0]
    assert call.target is not None
    assert call.target.qualname == "g"
    assert parsed.read_errors == []
    assert parsed.errors == {}


def test_parse_all_collects_read_errors_without_printing(tmp_path, capsys):
    missing = tmp_path / "nope.py"
    parsed = parse_all([item(missing, "nope")], ChartOptions())
    assert parsed.results == []
    assert len(parsed.read_errors) == 1
    assert "no such file" in parsed.read_errors[0]
    assert parsed.errors == {missing: parsed.read_errors[0]}
    assert capsys.readouterr().err == ""


def test_parse_all_keeps_source_text(tmp_path):
    (tmp_path / "a.py").write_text("def f():\n    pass\n")
    parsed = parse_all([item(tmp_path / "a.py", "a")], ChartOptions())
    assert parsed.results[0][1].source_text == "def f():\n    pass\n"


def test_parse_all_links_go_package_and_mixed_languages(tmp_path):
    auth = tmp_path / "internal/auth"
    auth.mkdir(parents=True)
    login = auth / "login.go"
    token = auth / "token.go"
    py = tmp_path / "script.py"
    login.write_text("package auth\nfunc Login() { signToken() }\n")
    token.write_text("package auth\nfunc signToken() {}\n")
    py.write_text("def helper():\n    return 1\n")
    parsed = parse_all(
        [
            item(login, "internal/auth/login"),
            item(token, "internal/auth/token"),
            item(py, "script"),
        ],
        ChartOptions(),
    )
    assert parsed.read_errors == []
    go_call = parsed.results[0][1].document.functions[0].calls[0]
    assert go_call.target is not None
    assert (go_call.target.module, go_call.target.qualname) == ("internal/auth", "signToken")
    assert parsed.results[2][1].document.language == "python"
