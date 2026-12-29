"""Run the Graphviz ``dot`` executable on DOT source, with a time limit."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

type Warn = Callable[[str], None]

# For the CLI's picture files. The call graph of a whole large project is legitimately slow
# (the Python standard library's takes about half a minute), so the limit only stops a
# `dot` that hangs. The desktop app's interactive layout uses a shorter one.
PICTURE_TIMEOUT = 300.0


class DotNotFound(Exception):
    """The ``dot`` executable is not installed or not on ``PATH``."""


class DotFailed(Exception):
    """``dot`` could not render the graph; the message can be shown to the user."""


def find_dot() -> str:
    """The absolute path of the first ``dot`` on ``PATH``; raises `DotNotFound` without one.
    Only absolute ``PATH`` entries count: the current directory may be an untrusted checkout
    with its own ``dot``, and Windows (`shutil.which` too) would look there first."""
    name = "dot.exe" if sys.platform == "win32" else "dot"
    for entry in os.environ.get("PATH", os.defpath).split(os.pathsep):
        directory = Path(entry.strip('"') if sys.platform == "win32" else entry)
        if directory.is_absolute() and (dot := shutil.which(str(directory / name))):
            return dot
    raise DotNotFound


def run_dot(
    dot_source: str,
    fmt: str,
    *,
    timeout: float,
    dot: str | None = None,
    warn: Warn | None = None,
) -> bytes:
    """``dot -T<fmt>`` on ``dot_source``, with the ``dot`` on ``PATH`` by default. Raises `DotNotFound` or `DotFailed`. Graphviz can
    succeed and still report problems (such as scaling down a large bitmap); each such line
    is passed to ``warn``."""
    program = find_dot() if dot is None else dot
    try:
        result = subprocess.run(
            [program, f"-T{fmt}"],
            input=dot_source.encode("utf-8"),
            capture_output=True,
            timeout=timeout,
            check=False,
        )
    except FileNotFoundError:
        raise DotNotFound from None
    except subprocess.TimeoutExpired:
        raise DotFailed(f"rendering took longer than {timeout:g} s") from None
    except OSError as error:
        raise DotFailed(f"Graphviz 'dot' could not be run: {error.strerror or error}") from None
    if result.returncode != 0:
        message = result.stderr.decode("utf-8", errors="replace").strip()
        raise DotFailed(message or f"dot exited with status {result.returncode}")
    if warn is not None:
        for line in result.stderr.decode("utf-8", errors="replace").splitlines():
            if line.strip():
                warn(line.strip())
    return result.stdout
