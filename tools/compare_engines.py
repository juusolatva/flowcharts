"""Compare the Rust engine with the Python one: same files and options, same JSON and messages.

    uv run python tools/compare_engines.py [--all-options] PATH [PATH ...]

Both command lines chart each PATH to JSON, in a run of its own. Differences are printed by
kind, with the first few of each; the exit code is 1 when there are any. Invalid code can be
"charted only by Rust", since the Rust engine checks syntax with tree-sitter alone.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import tempfile
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUST = ROOT / "target/release/flowcharts"
PYTHON = [sys.executable, "-c", "from flowcharts.cli import main; raise SystemExit(main())"]
OPTIONS = {
    "default": [],
    "variables": ["--variables", "--max-label", "200"],
    "minimal": ["--no-parameters", "--no-returns", "--no-module", "--max-label", "20"],
}
SHOWN = 8


def run(command: list[str], path: Path, options: list[str], out: Path) -> list[str]:
    """The messages of one run."""
    args = [*command, str(path), "-o", str(out), "-f", "json", *options]
    done = subprocess.run(args, capture_output=True, text=True, cwd=ROOT, check=False)
    if done.returncode not in (0, 1):
        sys.exit(f"{command[0]} failed with {done.returncode}:\n{done.stderr[-3000:]}")
    return done.stderr.splitlines()


def charts(path: Path) -> tuple[dict, dict[str, dict]]:
    """A document without its charts, and the charts by qualname."""
    document = json.loads(path.read_text())
    found = {chart["qualname"]: chart for chart in document.pop("functions")}
    if (module := document.pop("module")) is not None:
        found["<module>"] = module
    return document, found


def without_targets(chart: dict) -> dict:
    calls = [{**call, "target": None} for call in chart["calls"]]
    return {**chart, "calls": calls}


def compare_file(name: Path, old: Path, new: Path, found: dict[str, list[str]]) -> int:
    """Record the differences of one file; the number of charts that both have."""
    if not old.exists() or not new.exists():
        found["file only in " + ("Rust" if new.exists() else "Python")].append(str(name))
        return 0
    if old.read_bytes() == new.read_bytes():
        return len(charts(old)[1])
    (old_doc, old_charts), (new_doc, new_charts) = charts(old), charts(new)
    if old_doc != new_doc:
        found["document fields"].append(str(name))
    elif old_charts == new_charts:
        found["only JSON text or order"].append(str(name))
    record_charts(name, old_charts, new_charts, found)
    return len(old_charts.keys() & new_charts.keys())


def record_charts(name: Path, old_charts: dict, new_charts: dict, found: dict) -> None:
    for qualname in sorted(old_charts.keys() | new_charts.keys()):
        kind = difference(old_charts.get(qualname), new_charts.get(qualname))
        if kind is not None:
            found[kind].append(f"{name}: {qualname}")


def difference(a: dict | None, b: dict | None) -> str | None:
    """What differs between the Python and the Rust version of a chart, if anything."""
    if a == b:
        return None
    if a is None or b is None:
        return "charted only by " + ("Rust" if a is None else "Python")
    if without_targets(a) == without_targets(b):
        return "call targets"
    return "chart " + ", ".join(key for key in a if a[key] != b.get(key))


def compare(path: Path, options: list[str]) -> tuple[int, dict[str, list[str]]]:
    found: dict[str, list[str]] = defaultdict(list)
    with tempfile.TemporaryDirectory(prefix="flowcharts-compare-") as temporary:
        old, new = Path(temporary, "python"), Path(temporary, "rust")
        old_messages = run(PYTHON, path, [*options, "--no-call-graph"], old)
        new_messages = run([str(RUST)], path, options, new)
        files = {p.relative_to(old) for p in old.rglob("*.json")}
        files |= {p.relative_to(new) for p in new.rglob("*.json")}
        total = sum(compare_file(f, old / f, new / f, found) for f in sorted(files))
    found["messages: only from Python"] += sorted(set(old_messages) - set(new_messages))
    found["messages: only from Rust"] += sorted(set(new_messages) - set(old_messages))
    return total, {kind: items for kind, items in found.items() if items}


def compare_all(
    jobs: list[tuple[Path, list[str]]],
) -> tuple[int, dict[str, list[str]]]:
    total, merged = 0, defaultdict(list)
    with ThreadPoolExecutor(max_workers=6) as pool:
        for count, found in pool.map(lambda job: compare(*job), jobs):
            total += count
            for kind, items in found.items():
                merged[kind] += items
    return total, merged


def main() -> int:
    parser = argparse.ArgumentParser(description="Compare the Rust engine with the Python one.")
    parser.add_argument("paths", nargs="+", type=Path)
    parser.add_argument("--all-options", action="store_true", help="also compare with options set")
    args = parser.parse_args()
    chosen = list(OPTIONS.values()) if args.all_options else [OPTIONS["default"]]
    total, found = compare_all([(p.resolve(), options) for options in chosen for p in args.paths])
    print(f"{total} charts compared")
    for kind, items in sorted(found.items()):
        print("\n  ".join([f"\n{kind}: {len(items)}", *items[:SHOWN]]))
    return 1 if found or not total else 0


if __name__ == "__main__":
    sys.exit(main())
