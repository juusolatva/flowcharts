"""Turn ``PATH`` arguments into the files to chart and the output key of each.

A file argument is charted as given. A directory argument is walked recursively; the files
found get output keys relative to it, so the output tree mirrors the source tree.

Paths are checked with ``os.path``: before Python 3.14, ``Path.is_file()`` and the like raise
``PermissionError`` below an unreadable directory, where these give ``False``.
"""

from __future__ import annotations

import fnmatch
import os
from collections.abc import Container, Mapping
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath

from flowcharts.frontends import supported_extensions

_SKIPPED_DIRS = frozenset({"__pycache__", "vendor"})
_HINT = "run them separately with different --output directories"
DUPLICATE_HINT = "open them separately or open their parent directory"


@dataclass(frozen=True)
class Input:
    path: Path
    key: PurePosixPath  # output path relative to OUTDIR, without extension
    explicit: bool  # named on the command line (not only found by a walk)


@dataclass(frozen=True)
class Expansion:
    inputs: list[Input]
    warnings: list[str] = field(default_factory=list)  # complete lines, ready to print
    errors: list[str] = field(default_factory=list)


def expand(paths: list[Path], excludes: list[str]) -> Expansion:
    """Expand files and directories into deduplicated inputs, in argument order.

    A path that is not a directory (even a missing one) is passed through; parsing reports
    any problem with it. ``excludes`` apply only to files found by a walk.
    """
    found: list[Input] = []
    warnings: list[str] = []
    errors: list[str] = []
    for path in paths:
        if not os.path.isdir(path):
            # Python 3.12 and 3.13 give "..py" the stem "." and "...py" the stem "..",
            # which would put the outputs in or above OUTDIR itself.
            if path.stem in ("", ".", ".."):
                errors.append(f"{path}: error: cannot name its output; rename the file")
            else:
                found.append(Input(path, PurePosixPath(path.stem), explicit=True))
            continue
        walk_errors: list[str] = []
        walked = _walk(path, excludes, walk_errors)
        errors += walk_errors
        if not walked and not walk_errors:
            warnings.append(f"warning: {path}: no source files found")
        found += walked
    return Expansion(_dedupe(found), warnings, errors)


def _walk(top: Path, excludes: list[str], errors: list[str]) -> list[Input]:
    def report(err: OSError) -> None:
        errors.append(f"{err.filename or top}: error: cannot read directory: {err.strerror or err}")

    extensions = supported_extensions()
    found: list[tuple[tuple[str, ...], Input]] = []
    for dirpath, dirnames, filenames in os.walk(top, onerror=report):
        directory = Path(dirpath)
        rel_dir = PurePosixPath(*directory.relative_to(top).parts)
        dirnames[:] = sorted(
            name for name in dirnames if _walk_into(directory, rel_dir, name, excludes)
        )
        for name in filenames:
            path = directory / name
            rel = rel_dir / name
            if _charted(path, rel, extensions, excludes) and not _leads_outside(path, top):
                key = rel.parent / PurePosixPath(name).stem
                found.append((rel.parts, Input(path, key, explicit=False)))
    found.sort(key=lambda item: item[0])
    return [item for _, item in found]


def _walk_into(directory: Path, rel_dir: PurePosixPath, name: str, excludes: list[str]) -> bool:
    """Whether the walk descends into the subdirectory ``name``: not hidden, skipped, a link
    (a symlink or a Windows junction, which could lead back to a parent) or excluded."""
    if name.startswith(".") or name in _SKIPPED_DIRS:
        return False
    path = directory / name
    if os.path.islink(path) or os.path.isjunction(path):
        return False
    return not _excluded(rel_dir / name, True, excludes)


def _charted(
    path: Path, rel: PurePosixPath, extensions: Container[str], excludes: list[str]
) -> bool:
    """Whether a walked file is charted: a visible regular file of a supported language that
    no pattern excludes."""
    if path.name.startswith(".") or path.suffix.lower() not in extensions:
        return False
    return os.path.isfile(path) and not _excluded(rel, False, excludes)


def _leads_outside(path: Path, top: Path) -> bool:
    """Whether a walked file is a symlink to a file outside the walked directory. A checkout
    could use one to bring another file on the machine into its charts."""
    return os.path.islink(path) and not path.resolve().is_relative_to(top.resolve())


def _excluded(rel: PurePosixPath, is_dir: bool, excludes: list[str]) -> bool:
    """A pattern without ``/`` matches any file or directory name; one with ``/`` matches the
    path relative to the walked directory. A trailing ``/`` restricts it to directories."""
    for pattern in excludes:
        dir_only = pattern.endswith("/")
        pattern = pattern.rstrip("/")
        if dir_only and not is_dir:
            continue
        target = rel.as_posix() if "/" in pattern else rel.name
        if fnmatch.fnmatchcase(target, pattern):
            return True
    return False


def _dedupe(found: list[Input]) -> list[Input]:
    """One input per file (by resolved path): the first way it was reached, explicit if any
    way was."""
    by_file: dict[Path, Input] = {}
    for item in found:
        key = item.path.resolve()
        if key not in by_file:
            by_file[key] = item
        elif item.explicit and not by_file[key].explicit:
            first = by_file[key]
            by_file[key] = Input(first.path, first.key, explicit=True)
    return list(by_file.values())


def collision_error(inputs: list[Input], reserved: Mapping[str, str] | None = None) -> str | None:
    """The error for two inputs whose outputs would overlap, or ``None``: a key in
    ``reserved`` (mapped to the message tail explaining why), the same key, or one key whose
    segments are a proper prefix of another's (``OUTDIR/K/`` is shared). Keys are compared as
    a case-insensitive file system would (``A`` and ``a`` collide)."""
    return (
        _reserved_collision(inputs, reserved or {})
        or _same_key_collision(inputs)
        or _prefix_collision(inputs)
    )


def _folded_parts(item: Input) -> tuple[str, ...]:
    return tuple(case_key(part) for part in item.key.parts)


def _reserved_collision(inputs: list[Input], reserved: Mapping[str, str]) -> str | None:
    taken = {case_key(key): (key, reason) for key, reason in reserved.items()}
    for item in inputs:
        if (hit := taken.get(case_key(item.key.as_posix()))) is not None:
            key, reason = hit
            how = "" if key == item.key.as_posix() else f", which differs only in case from '{key}'"
            return f"error: output name collision: {item.path} maps to '{item.key}'{how}; {reason}"
    return None


def _same_key_collision(inputs: list[Input]) -> str | None:
    by_key: dict[tuple[str, ...], Input] = {}
    for item in inputs:
        parts = _folded_parts(item)
        if (first := by_key.get(parts)) is not None:
            if first.key == item.key:
                maps = f"both map to '{item.key}'"
            else:
                maps = f"map to '{first.key}' and '{item.key}', which differ only in case"
            return f"error: output name collision: {first.path} and {item.path} {maps}; {_HINT}"
        by_key[parts] = item
    return None


def _prefix_collision(inputs: list[Input]) -> str | None:
    """Called only when no two keys are equal, so each folded key maps to one input."""
    by_key = {_folded_parts(item): item for item in inputs}
    for item in inputs:
        parts = _folded_parts(item)
        for n in range(1, len(parts)):
            if (short := by_key.get(parts[:n])) is not None:
                case = (
                    ""
                    if short.key.parts == item.key.parts[:n]
                    else " (the names differ only in case)"
                )
                return (
                    f"error: output name collision: {short.path} maps to '{short.key}' and "
                    f"{item.path} to '{item.key}', which would share the directory "
                    f"'{short.key}'{case}; {_HINT}"
                )
    return None


def case_key(name: str) -> str:
    """``name`` as a case-insensitive file system compares it: each character upper-cased on
    its own (``σ`` and ``ς`` both become ``Σ``), and kept when that would give several (``ß``
    stays ``ß``, so it does not match ``ss``)."""
    return "".join(upper if len(upper := char.upper()) == 1 else char for char in name)


def drop_duplicate_keys(inputs: list[Input]) -> tuple[list[Input], list[str]]:
    """Keep the first input per output key; each dropped one yields an error message."""
    first: dict[PurePosixPath, Input] = {}
    kept: list[Input] = []
    messages: list[str] = []
    for item in inputs:
        if (other := first.get(item.key)) is None:
            first[item.key] = item
            kept.append(item)
        else:
            messages.append(
                f"error: output name collision: {other.path} and {item.path} "
                f"both map to '{item.key}'; {DUPLICATE_HINT}; showing only {other.path}"
            )
    return kept, messages
