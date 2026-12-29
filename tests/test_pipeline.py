from pathlib import Path, PurePosixPath

import pytest

from flowcharts import pipeline
from flowcharts.inputs import Input
from flowcharts.ir import ChartOptions
from flowcharts.pipeline import parse_all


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


def test_parse_all_skips_files_over_the_size_limit(tmp_path, monkeypatch):
    monkeypatch.setattr(pipeline, "MAX_SOURCE_BYTES", 1024 * 1024)
    text = b"def f():\n    pass\n"
    fits, large = tmp_path / "fits.py", tmp_path / "large.py"
    fits.write_bytes(text.ljust(1024 * 1024, b"\n"))
    large.write_bytes(text.ljust(1024 * 1024 + 1, b"\n"))
    parsed = parse_all([item(large, "large"), item(fits, "fits")], ChartOptions())
    assert parsed.read_errors == [f"{large}: error: file is larger than 1 MiB"]
    assert [i.path for i, _ in parsed.results] == [fits]


@pytest.mark.skipif(not Path("/dev/zero").exists(), reason="needs /dev/zero")
def test_parse_all_stops_reading_at_the_size_limit(tmp_path):
    endless = tmp_path / "endless.go"
    endless.symlink_to("/dev/zero")
    parsed = parse_all([item(endless, "endless")], ChartOptions())
    assert parsed.read_errors == [f"{endless}: error: file is larger than 8 MiB"]
