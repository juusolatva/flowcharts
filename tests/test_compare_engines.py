"""tools/compare_engines.py, with a stand-in for the Rust engine that alters Python's output."""

import importlib.util
import json
import sys
from collections.abc import Callable
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
SOURCE = """\
import os

def first():
    return os.getcwd()

def second():
    return first()
"""


@pytest.fixture
def tool():
    spec = importlib.util.spec_from_file_location(
        "compare_engines", ROOT / "tools/compare_engines.py"
    )
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@pytest.fixture
def compare(tool, tmp_path, monkeypatch, capsys):
    """Compare the engines on SOURCE, with ``alter`` applied to the Rust one's JSON file."""
    source = tmp_path / "mod.py"
    source.write_text(SOURCE)
    monkeypatch.setenv("PYTHONPATH", str(ROOT / "src"))
    real_run = tool.run

    def compare(
        alter: Callable[[Path], object], *arguments: str, messages: tuple[str, ...] = ()
    ) -> tuple[int, str]:
        def run(command: list[str], path: Path, options: list[str], out: Path) -> list[str]:
            if command != [str(tool.RUST)]:
                return real_run(command, path, options, out)
            lines = real_run(tool.PYTHON, path, [*options, "--no-call-graph"], out)
            alter(out / "mod.json")
            return [*lines, *messages]

        monkeypatch.setattr(tool, "run", run)
        monkeypatch.setattr(sys, "argv", ["compare_engines.py", *arguments, str(source)])
        return tool.main(), capsys.readouterr().out

    return compare


def edit(change: Callable[[dict], object]) -> Callable[[Path], None]:
    """Change the document in a JSON file."""

    def alter(path: Path) -> None:
        document = json.loads(path.read_text())
        change(document)
        path.write_text(json.dumps(document, indent=2))

    return alter


def same(_path: Path) -> None:
    pass


def test_equal_output_is_no_difference(compare):
    assert compare(same) == (0, "2 charts compared\n")


def test_all_options_runs_every_option_set(compare):
    assert compare(same, "--all-options") == (0, "6 charts compared\n")


@pytest.mark.parametrize(
    ("alter", "kind", "item"),
    [
        (Path.unlink, "file only in Python", "mod.json"),
        (edit(lambda d: d.update(language="go")), "document fields", "mod.json"),
        (edit(lambda d: d["functions"].pop()), "charted only by Python", "mod.json: second"),
        (
            edit(lambda d: d["functions"].append({**d["functions"][0], "qualname": "new"})),
            "charted only by Rust",
            "mod.json: new",
        ),
        (
            edit(lambda d: d["functions"][1]["calls"][0].update(target=None)),
            "call targets",
            "mod.json: second",
        ),
        (edit(lambda d: d["functions"][0]["edges"].pop()), "chart edges", "mod.json: first"),
        (edit(lambda d: d["functions"].reverse()), "only JSON text or order", "mod.json"),
        (
            lambda path: path.write_text(json.dumps(json.loads(path.read_text()))),
            "only JSON text or order",
            "mod.json",
        ),
    ],
)
def test_each_kind_of_difference_is_reported(compare, alter, kind, item):
    code, out = compare(alter)
    assert code == 1
    assert out.split("\n", 1)[1] == f"\n{kind}: 1\n  {item}\n"


def test_messages_are_compared(compare):
    code, out = compare(same, messages=("mod.py:1: warning: new",))
    assert code == 1
    assert "messages: only from Rust: 1\n  mod.py:1: warning: new\n" in out


def test_comparing_nothing_fails(compare, tmp_path):
    (tmp_path / "mod.py").write_text("")
    assert compare(same) == (1, "0 charts compared\n")


def test_an_engine_that_crashes_stops_the_comparison(tool, tmp_path):
    with pytest.raises(SystemExit, match="failed with 3"):
        tool.run([sys.executable, "-c", "raise SystemExit(3)"], tmp_path, [], tmp_path)
