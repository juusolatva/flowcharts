"""Freeze the desktop engine (``python -m flowcharts.desktop``) into a portable directory.

Run from anywhere in the checkout:

    uv run --group packaging python desktop/packaging/freeze_engine.py

The result, ``build/engine/flowcharts-engine/``, is the directory that the CMake option
``FLOWCHARTS_ENGINE_DIR`` names when building a release package (see ``package.cmake``).
"""

from __future__ import annotations

import argparse
import importlib
import sys
import sysconfig
from collections.abc import Callable
from importlib import metadata
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
NAME = "flowcharts-engine"
# Standard modules the engine never imports. Leaving them out keeps OpenSSL and mpdecimal (and
# their licences) out of the package.
EXCLUDED = ("ssl", "_ssl", "hashlib", "_hashlib", "decimal", "_decimal", "_pydecimal")
# The distributions frozen into the engine; PyInstaller contributes its bootloader.
PACKAGES = ("tree-sitter", "tree-sitter-go", "tree-sitter-python", "graphviz", "pyinstaller")
# Licences of code compiled into a distribution that its wheel does not ship, in licenses/.
EXTRA_LICENCES = {"tree-sitter": "tree-sitter-ICU-LICENSE.txt"}
NOTICES = "THIRD-PARTY-NOTICES.txt"
NATIVE_LIBRARIES = {
    "zlib": "zlib licence, https://zlib.net",
    "bzip2": "bzip2 licence, https://sourceware.org/bzip2/",
    "xz/liblzma": "0BSD, https://tukaani.org/xz/",
    "libffi": "MIT, https://sourceware.org/libffi/",
}
LICENCE_NAMES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT")
RULE = "\n" + "=" * 78 + "\n"


def pyinstaller_arguments(dist: Path, work: Path) -> list[str]:
    return [
        "--noconfirm",
        "--clean",
        "--onedir",  # starts faster than --onefile, which unpacks itself on every launch
        "--console",  # the engine talks over stdin/stdout
        "--name",
        NAME,
        "--paths",
        str(ROOT / "src"),
        "--distpath",
        str(dist),
        "--workpath",
        str(work),
        "--specpath",
        str(work),
        *(argument for module in EXCLUDED for argument in ("--exclude-module", module)),
        str(ROOT / "src" / "flowcharts" / "desktop" / "__main__.py"),
    ]


def native_libraries(version: tuple[int, int] = sys.version_info[:2]) -> str:
    """The libraries the Python runtime brings along, which its own licence does not cover."""
    libraries = dict(NATIVE_LIBRARIES)
    if version >= (3, 14):  # compression.zstd
        libraries["zstd"] = "BSD-3-Clause, https://facebook.github.io/zstd/"
    listed = "\n".join(f"- {name} ({licence})" for name, licence in libraries.items())
    return f"The Python runtime here also contains these libraries, under their own licences:\n{listed}\n"


def python_licence() -> str:
    for directory in (Path(sysconfig.get_path("stdlib")), Path(sys.base_prefix)):
        for name in ("LICENSE.txt", "LICENSE"):
            if (directory / name).is_file():
                return (directory / name).read_text(encoding="utf-8")
    raise LookupError(f"Python's LICENSE was not found under {sys.base_prefix}")


def is_licence_file(file: metadata.PackagePath) -> bool:
    if not file.parts[0].endswith(".dist-info"):
        return False
    return "licenses" in file.parts or file.name.upper().startswith(LICENCE_NAMES)


def package_licences(name: str) -> str:
    """The licence files in a distribution's .dist-info directory, plus those it leaves out."""
    try:
        distribution = metadata.distribution(name)
    except metadata.PackageNotFoundError:
        raise LookupError(f"{name} is not installed, so its licence cannot be bundled") from None
    texts = [
        file.read_text(encoding="utf-8")
        for file in distribution.files or []
        if is_licence_file(file)
    ]
    if not texts:
        raise LookupError(f"{name} ships no licence file")
    if name in EXTRA_LICENCES:
        extra = ROOT / "desktop" / "packaging" / "licenses" / EXTRA_LICENCES[name]
        texts.append(extra.read_text(encoding="utf-8"))
    return f"{name} {distribution.version}\n\n" + "\n".join(texts)


def engine_notices(packages: tuple[str, ...] = PACKAGES) -> str:
    """The licences of everything frozen into the engine, to ship beside it."""
    sections = [
        f"Python {sys.version.split()[0]}\n\n{python_licence()}\n{native_libraries()}",
        *(package_licences(name) for name in packages),
    ]
    return "Licences of the software in the frozen flowcharts engine." + RULE + RULE.join(sections)


def run_pyinstaller(arguments: list[str]) -> None:
    """PyInstaller's documented Python entry point; it exits with an error if freezing fails."""
    importlib.import_module("PyInstaller.__main__").run(arguments)


def main(
    argv: list[str] | None = None, pyinstaller: Callable[[list[str]], None] = run_pyinstaller
) -> int:
    parser = argparse.ArgumentParser(description="Freeze the desktop engine with PyInstaller.")
    parser.add_argument("--dist", type=Path, default=ROOT / "build" / "engine")
    parser.add_argument("--work", type=Path, default=ROOT / "build" / "pyinstaller")
    args = parser.parse_args(argv)
    notices = engine_notices()  # before freezing: a missing licence stops the build early
    pyinstaller(pyinstaller_arguments(args.dist, args.work))
    (args.dist / NAME / NOTICES).write_text(notices, encoding="utf-8")
    print(f"Frozen engine: {args.dist / NAME}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
