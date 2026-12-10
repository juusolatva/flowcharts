"""Check that an unpacked package's app starts on its own and keeps running.

    python desktop/packaging/smoke_test.py PATH/TO/flowcharts-desktop[.exe] SOURCE.py

The app runs with a clean environment: PATH holds only the system directories and no Qt or
library search variables are passed on, so a library missing from the package cannot be found
elsewhere on the machine. On Linux, run it under a display server (for example xvfb-run).
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path

# Variables a GUI program needs for its display, locale and profile; nothing else passes.
KEPT = (
    "DISPLAY",
    "LANG",
    "LC_ALL",
    "XAUTHORITY",
    "XDG_RUNTIME_DIR",
    "HOME",
    "USERPROFILE",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "TEMP",
    "TMP",
    "APPDATA",
    "LOCALAPPDATA",
)
# Seconds the app gets to quit once asked to, before it is killed.
TERMINATE_GRACE = 5.0


def clean_environment(environment: dict[str, str]) -> dict[str, str]:
    kept = {name: value for name, value in environment.items() if name.upper() in KEPT}
    if sys.platform == "win32":
        root = environment.get("SYSTEMROOT", r"C:\Windows")
        kept["PATH"] = f"{root}\\System32;{root}"
    else:
        kept["PATH"] = "/usr/bin:/bin"
    return kept


def suppress_error_dialogs() -> None:
    """Make Windows end a program that lacks a DLL instead of showing a dialog that waits."""
    if sys.platform == "win32":
        import ctypes

        sem_failcriticalerrors, sem_nogpfaulterrorbox = 0x0001, 0x0002
        ctypes.windll.kernel32.SetErrorMode(sem_failcriticalerrors | sem_nogpfaulterrorbox)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Start a packaged app and check it keeps running.")
    parser.add_argument("app", type=Path)
    parser.add_argument("source", type=Path)
    parser.add_argument("--seconds", type=float, default=8.0)
    args = parser.parse_args(argv)
    suppress_error_dialogs()  # inherited by the app
    process = subprocess.Popen(
        [str(args.app.resolve()), str(args.source.resolve())],
        env=clean_environment(dict(os.environ)),
        cwd=args.app.resolve().parent,
    )
    try:
        code = process.wait(timeout=args.seconds)
    except subprocess.TimeoutExpired:
        process.terminate()
        try:
            process.wait(timeout=TERMINATE_GRACE)
        except subprocess.TimeoutExpired:  # a modal dialog or a hang
            process.kill()
            process.wait()
        print(f"{args.app.name} kept running for {args.seconds:g} s")
        return 0
    print(f"{args.app.name} exited after starting, with code {code:#x}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
