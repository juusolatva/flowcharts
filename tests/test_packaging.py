"""The packaging scripts in desktop/packaging/ (not part of the installed package)."""

import importlib.util
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]


def load(name: str):
    spec = importlib.util.spec_from_file_location(
        name, ROOT / "desktop" / "packaging" / f"{name}.py"
    )
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_engine_notices_carry_the_licences_of_what_is_bundled():
    freeze = load("freeze_engine")
    assert "tree-sitter-go" in freeze.PACKAGES
    text = freeze.engine_notices(
        ("tree-sitter", "tree-sitter-go", "tree-sitter-python", "graphviz")
    )
    assert "PYTHON SOFTWARE FOUNDATION LICENSE" in text
    for name in ("tree-sitter", "tree-sitter-go", "tree-sitter-python", "graphviz"):
        assert f"\n{name} " in text
    assert text.count("Permission is hereby granted") >= 4  # the MIT licences, in full
    for library in ("zlib", "bzip2", "xz", "libffi"):
        assert library in text


def test_engine_notices_carry_the_icu_licence_of_tree_sitter():
    # The tree-sitter library compiles in ICU code, but its wheel ships only the MIT licence.
    text = load("freeze_engine").engine_notices(("tree-sitter",))
    assert "COPYRIGHT AND PERMISSION NOTICE (ICU 58 and later)" in text
    assert "Nara Institute of Science" in text


def test_zstd_is_listed_only_for_the_pythons_that_have_it():
    freeze = load("freeze_engine")
    assert "zstd" not in freeze.native_libraries((3, 13))
    assert "zstd" in freeze.native_libraries((3, 14))


def test_a_licence_that_cannot_be_found_is_an_error():
    freeze = load("freeze_engine")
    with pytest.raises(LookupError, match="no-such-package"):
        freeze.engine_notices(("no-such-package",))


@pytest.mark.parametrize(
    ("name", "expected"),
    [
        ("LICENSE", True),
        ("LICENCE.md", True),
        ("COPYING", True),
        ("COPYRIGHT", True),
        ("RECORD", False),
    ],
)
def test_licence_files_are_found_by_their_usual_names(name, expected):
    freeze = load("freeze_engine")
    file = freeze.metadata.PackagePath("pkg-1.0.dist-info", name)
    assert freeze.is_licence_file(file) is expected


def test_the_engine_is_frozen_from_the_desktop_entry_point(tmp_path):
    arguments = load("freeze_engine").pyinstaller_arguments(tmp_path / "dist", tmp_path / "work")
    assert arguments[-1].endswith(str(Path("flowcharts", "desktop", "__main__.py")))
    assert arguments[arguments.index("--name") + 1] == "flowcharts-engine"
    excluded = arguments.index("ssl")
    assert arguments[excluded - 1 : excluded + 1] == ["--exclude-module", "ssl"]


def test_freezing_writes_the_notices_beside_the_engine(tmp_path, monkeypatch):
    freeze = load("freeze_engine")
    notices = freeze.engine_notices
    # PyInstaller itself is only installed with the packaging group.
    monkeypatch.setattr(freeze, "engine_notices", lambda: notices(("tree-sitter-python",)))
    frozen: list[list[str]] = []

    def fake_pyinstaller(arguments: list[str]) -> None:
        frozen.append(arguments)
        (tmp_path / "dist" / "flowcharts-engine").mkdir(parents=True)

    argv = ["--dist", str(tmp_path / "dist"), "--work", str(tmp_path / "work")]
    assert freeze.main(argv, pyinstaller=fake_pyinstaller) == 0
    assert frozen[0][frozen[0].index("--distpath") + 1] == str(tmp_path / "dist")
    written = tmp_path / "dist" / "flowcharts-engine" / "THIRD-PARTY-NOTICES.txt"
    assert "tree-sitter-python" in written.read_text(encoding="utf-8")


def test_smoke_test_runs_the_app_with_only_the_system_path():
    environment = {
        "PATH": "/opt/Qt/bin:/usr/bin",
        "LD_LIBRARY_PATH": "/opt/Qt/lib",
        "QT_PLUGIN_PATH": "/opt/Qt/plugins",
        "DISPLAY": ":99",
    }
    clean = load("smoke_test").clean_environment(environment)
    assert "/opt/Qt" not in clean["PATH"]
    assert clean["DISPLAY"] == ":99"
    assert "LD_LIBRARY_PATH" not in clean
    assert "QT_PLUGIN_PATH" not in clean


def test_smoke_test_fails_when_the_app_exits_early(tmp_path):
    source = tmp_path / "a.py"
    source.write_text("pass\n")
    smoke = load("smoke_test")
    assert smoke.main([sys.executable, str(source), "--seconds", "20"]) == 1  # runs a.py, exits
    sleeper = tmp_path / "sleep.py"
    sleeper.write_text("import time\ntime.sleep(30)\n")
    assert smoke.main([sys.executable, str(sleeper), "--seconds", "1"]) == 0


@pytest.mark.skipif(sys.platform == "win32", reason="Windows cannot ignore terminate()")
def test_smoke_test_kills_an_app_that_ignores_termination(tmp_path, monkeypatch):
    stubborn = tmp_path / "stubborn.py"
    stubborn.write_text(
        "import signal, sys, time\n"
        "signal.signal(signal.SIGTERM, signal.SIG_IGN)\n"
        "print('ready', flush=True)\n"
        "time.sleep(30)\n"
    )
    smoke = load("smoke_test")
    monkeypatch.setattr(smoke, "TERMINATE_GRACE", 0.5)
    assert smoke.main([sys.executable, str(stubborn), "--seconds", "2"]) == 0
