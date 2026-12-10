"""The packaging scripts in desktop/packaging/ (not part of the installed package)."""

import importlib.util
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
