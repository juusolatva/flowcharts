import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

from flowcharts.backends.dot_runner import DotFailed, DotNotFound, find_dot, run_dot

needs_dot = pytest.mark.skipif(shutil.which("dot") is None, reason="Graphviz not installed")


@needs_dot
def test_renders_with_graphviz():
    assert b"<svg" in run_dot("digraph { a -> b }", "svg", timeout=30)


def fake_run(monkeypatch, outcome):
    calls = []

    def run(args, **kwargs):
        calls.append((args, kwargs))
        if isinstance(outcome, BaseException):
            raise outcome
        return outcome

    monkeypatch.setattr(subprocess, "run", run)
    return calls


def test_passes_the_source_format_and_timeout(monkeypatch):
    calls = fake_run(monkeypatch, subprocess.CompletedProcess([], 0, b"<svg/>", b""))
    assert run_dot("digraph { é }", "png", dot="custom-dot", timeout=7) == b"<svg/>"
    ((args, kwargs),) = calls
    assert args == ["custom-dot", "-Tpng"]
    assert kwargs["input"] == "digraph { é }".encode()
    assert kwargs["timeout"] == 7


def test_missing_executable(monkeypatch):
    fake_run(monkeypatch, FileNotFoundError(2, "No such file or directory"))
    with pytest.raises(DotNotFound):
        run_dot("digraph {}", "svg", dot="dot", timeout=30)


def test_other_start_failure_is_a_failed_render(monkeypatch):
    fake_run(monkeypatch, PermissionError(13, "Permission denied"))
    with pytest.raises(DotFailed, match="could not be run: Permission denied"):
        run_dot("digraph {}", "svg", dot="dot", timeout=30)


def test_timeout(monkeypatch):
    fake_run(monkeypatch, subprocess.TimeoutExpired("dot", 5))
    with pytest.raises(DotFailed, match="took longer than 5 s"):
        run_dot("digraph {}", "svg", dot="dot", timeout=5)


def test_non_zero_exit_reports_graphviz_message(monkeypatch):
    fake_run(monkeypatch, subprocess.CompletedProcess([], 1, b"", b"Error: syntax error\n"))
    with pytest.raises(DotFailed, match="^Error: syntax error$"):
        run_dot("digraph {", "svg", dot="dot", timeout=30)


def test_non_zero_exit_without_message(monkeypatch):
    fake_run(monkeypatch, subprocess.CompletedProcess([], -9, b"", b""))
    with pytest.raises(DotFailed, match="dot exited with status -9"):
        run_dot("digraph {}", "svg", dot="dot", timeout=30)


def test_warnings_from_a_successful_render_are_passed_on(monkeypatch):
    stderr = b"Warning: graph is too large for cairo-renderer bitmaps. Scaling by 0.5\n\n"
    fake_run(monkeypatch, subprocess.CompletedProcess([], 0, b"PNG", stderr))
    warnings = []
    assert run_dot("digraph {}", "png", dot="dot", timeout=30, warn=warnings.append) == b"PNG"
    assert warnings == ["Warning: graph is too large for cairo-renderer bitmaps. Scaling by 0.5"]


def test_warnings_are_optional(monkeypatch):
    fake_run(monkeypatch, subprocess.CompletedProcess([], 0, b"PNG", b"Warning: x\n"))
    assert run_dot("digraph {}", "png", dot="dot", timeout=30) == b"PNG"


def fake_dot(directory: Path) -> str:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / ("dot.exe" if sys.platform == "win32" else "dot")
    path.write_bytes(b"")
    path.chmod(0o755)
    return str(path)


def set_path(monkeypatch, *entries: object) -> None:
    monkeypatch.setenv("PATH", os.pathsep.join(map(str, entries)))


def test_dot_is_the_first_one_on_path(tmp_path, monkeypatch):
    first, _ = fake_dot(tmp_path / "a"), fake_dot(tmp_path / "b")
    set_path(monkeypatch, tmp_path / "none", tmp_path / "a", tmp_path / "b")
    assert find_dot() == first


def test_dot_in_the_current_directory_is_never_run(tmp_path, monkeypatch):
    # Windows would try the current directory before PATH; relative entries mean it too.
    fake_dot(tmp_path)
    fake_dot(tmp_path / "bin")
    monkeypatch.chdir(tmp_path)
    set_path(monkeypatch, "", ".", "bin")
    calls = fake_run(monkeypatch, subprocess.CompletedProcess([], 0, b"", b""))
    with pytest.raises(DotNotFound):
        run_dot("digraph {}", "svg", timeout=30)
    assert calls == []


def test_dot_is_run_by_its_absolute_path(tmp_path, monkeypatch):
    dot = fake_dot(tmp_path)
    set_path(monkeypatch, tmp_path)
    calls = fake_run(monkeypatch, subprocess.CompletedProcess([], 0, b"", b""))
    run_dot("digraph {}", "svg", timeout=30)
    assert calls[0][0] == [dot, "-Tsvg"]


@pytest.mark.skipif(sys.platform != "win32", reason="PATH entries are only quoted on Windows")
def test_quoted_path_entries_are_searched(tmp_path, monkeypatch):
    dot = fake_dot(tmp_path)
    set_path(monkeypatch, f'"{tmp_path}"')
    assert find_dot() == dot
