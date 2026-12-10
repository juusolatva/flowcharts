"""The packaging scripts in desktop/packaging/ (not part of the installed package)."""

import importlib.util
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]


def load_freeze():
    spec = importlib.util.spec_from_file_location(
        "freeze_engine", ROOT / "desktop" / "packaging" / "freeze_engine.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_engine_notices_carry_the_licences_of_what_is_bundled():
    freeze = load_freeze()
    text = freeze.engine_notices(("tree-sitter", "tree-sitter-python", "graphviz"))
    assert "PYTHON SOFTWARE FOUNDATION LICENSE" in text
    for name in ("tree-sitter", "tree-sitter-python", "graphviz"):
        assert f"\n{name} " in text
    assert text.count("Permission is hereby granted") >= 3  # the MIT licences, in full
    for library in ("zlib", "bzip2", "xz", "zstd", "libffi"):
        assert library in text


def test_a_licence_that_cannot_be_found_is_an_error():
    with pytest.raises(LookupError, match="no-such-package"):
        load_freeze().engine_notices(("no-such-package",))


def test_the_engine_is_frozen_from_the_desktop_entry_point(tmp_path):
    arguments = load_freeze().pyinstaller_arguments(tmp_path / "dist", tmp_path / "work")
    assert arguments[-1].endswith(str(Path("pyflowcharts", "desktop", "__main__.py")))
    assert arguments[arguments.index("--name") + 1] == "flowcharts-engine"
    assert ["--exclude-module", "ssl"] == arguments[
        arguments.index("ssl") - 1 : arguments.index("ssl") + 1
    ]


def load_smoke():
    spec = importlib.util.spec_from_file_location(
        "smoke_test", ROOT / "desktop" / "packaging" / "smoke_test.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_smoke_test_runs_the_app_with_only_the_system_path():
    environment = {
        "PATH": "/opt/Qt/bin:/usr/bin",
        "LD_LIBRARY_PATH": "/opt/Qt/lib",
        "QT_PLUGIN_PATH": "/opt/Qt/plugins",
        "DISPLAY": ":99",
    }
    clean = load_smoke().clean_environment(environment)
    assert "/opt/Qt" not in clean["PATH"]
    assert clean["DISPLAY"] == ":99"
    assert "LD_LIBRARY_PATH" not in clean
    assert "QT_PLUGIN_PATH" not in clean


def test_smoke_test_fails_when_the_app_exits_early(tmp_path):
    source = tmp_path / "a.py"
    source.write_text("pass\n")
    smoke = load_smoke()
    assert smoke.main([sys.executable, str(source), "--seconds", "20"]) == 1  # runs a.py, exits
    sleeper = tmp_path / "sleep.py"
    sleeper.write_text("import time\ntime.sleep(30)\n")
    assert smoke.main([sys.executable, str(sleeper), "--seconds", "1"]) == 0
