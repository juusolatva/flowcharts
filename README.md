# flowcharts

[![CI](https://github.com/juusolatva/flowcharts/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/juusolatva/flowcharts/actions/workflows/ci.yml)
[![Quality Gate Status](https://sonarcloud.io/api/project_badges/measure?project=juusolatva_flowcharts&metric=alert_status)](https://sonarcloud.io/summary/overall?id=juusolatva_flowcharts)
[![CodeScene Average Code Health](https://codescene.io/projects/88703/status-badges/average-code-health)](https://codescene.io/projects/88703)
[![Coverage](https://sonarcloud.io/api/project_badges/measure?project=juusolatva_flowcharts&metric=coverage)](https://sonarcloud.io/summary/overall?id=juusolatva_flowcharts)
[![Ruff](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/astral-sh/ruff/main/assets/badge/v2.json)](https://github.com/astral-sh/ruff)
[![Python](https://img.shields.io/badge/python-3.12%20%7C%203.13%20%7C%203.14-blue)](https://www.python.org/downloads/)

`flowcharts` reads Python (`.py`) and Go (`.go`) source files (or whole directories of them) and draws a **control-flow flowchart for every function**: branches, loops, `try`/`except`/`finally`, `match`, `with`, `switch`/type `switch`, `select`, `defer`, `go`, `fallthrough`, returns, raises and panics. The start node shows the function's parameters, return nodes show the returned value, and variable assignments can optionally be shown too. A Python file whose top level does work, such as a script with an `if __name__ == "__main__":` block, also gets a module-level chart (Go has no arbitrary top-level executable statements; `init()` functions are charted as functions). Each run also draws a **call graph** of the charted functions, clustered by file. Charts are written as SVG/PNG images, DOT, Mermaid, and JSON, or browsed in a desktop app that updates as you edit (see [Desktop app](#desktop-app-preview)).

The JSON output (schema version 3) is the stable, machine-readable format. It holds the full graph, source locations and every call with its resolved target, and is meant for other tools.

## Installation

Requires Python ≥ 3.12 and [uv](https://docs.astral.sh/uv/).

```bash
uv sync
```

SVG and PNG output also need the Graphviz `dot` executable:

```bash
sudo apt install graphviz     # Debian/Ubuntu
brew install graphviz         # macOS
```

On Windows, install it from <https://graphviz.org/download/> and make sure its `bin` folder is on `PATH` (`dot -V` in a new terminal). `dot` is only looked up in the absolute directories on `PATH`, never in the current directory, which may be a checkout you don't trust.

JSON, DOT and Mermaid output work without Graphviz.

## Usage

```bash
uv run flowcharts mymodule.py                     # SVG + JSON into ./flowcharts
uv run flowcharts mymodule.py -f json mermaid     # choose formats
uv run flowcharts mymodule.py --variables         # also show plain assignments like `n = 0`
uv run flowcharts mymodule.py --function load Inventory.find   # only some functions
uv run flowcharts a.py b.py -o docs/charts --max-label 40
uv run flowcharts src/ --exclude tests 'migrations/'   # a whole tree, skipping some names
uv run flowcharts cmd/ internal/ --exclude '*_test.go' # Go packages, skipping test files
uv run flowcharts script.py --function '<module>'      # only the module-level chart
uv run flowcharts src/ --no-module                     # functions only
```

| Option | Meaning |
|---|---|
| `-o, --output OUTDIR` | Output directory (default `flowcharts`) |
| `-f, --format FORMAT ...` | Any of `json dot svg png mermaid` (default `svg json`) |
| `--variables` | Show assignments without calls (assignments containing a call are always shown, and so are assignments in a block that would otherwise be empty) |
| `--no-parameters` | Start node shows `def name(...)` / `func name(...)` instead of the full signature |
| `--no-returns` | Return nodes show `return` without the value |
| `--no-module` | Never draw module-level charts |
| `--no-call-graph` | Do not write the run's call graph picture (the JSON still records calls) |
| `--function QUALNAME ...` | Only chart these functions (`<module>` selects module-level charts); repeatable |
| `--exclude GLOB ...` | When walking a directory, skip matching files and directories: a pattern without `/` matches names at any depth, one with `/` matches the path relative to the directory, and a trailing `/` matches directories only; repeatable |
| `--max-label N` | Truncate node labels to N characters (default 60) |
| `--version` | Print the version and exit |

Put the input paths **before** options that take several values (`-f`, `--function`, `--exclude`).

A directory is walked recursively. Only files with a supported extension (`.py`, `.go`) are charted; hidden files and directories, `__pycache__`, `vendor`, directory symlinks, Windows junctions and symlinks to files outside the walked directory are skipped. A symlink named on the command line is followed.

### Module-level charts

A file gets a module chart when its top level has a statement other than a docstring, imports, `def`/`class`, assignments, `type` aliases, `pass`, `...` or `global`, for example an `if __name__ == "__main__":` block, a loop, a `try` or a bare call. Library modules that only import and define things get none. Its start node reads `module <file stem>`, and its node IDs start with `<module>#`. Code in class bodies is charted only through the methods.

### Output layout

```
OUTDIR/
├── callgraph.svg              # the run's call graph (not for json-only runs)
├── mymodule.json              # one JSON document per source file (if json selected)
├── mymodule.svg               # the module-level chart, if the file has one
└── mymodule/
    ├── load.svg               # one file per function and format
    ├── Inventory.find.svg
    └── Inventory.size@L25.svg # later duplicates (e.g. property setters) get @L<line>
```

Files found by walking a directory keep their path relative to it: `flowcharts src/` writes `src/pkg/io/load.py` to `OUTDIR/pkg/io/load.json`, `load.svg` and `load/`. Two inputs whose outputs would overlap (the same relative path, `foo.py` beside `foo.go`, or `pkg/mod.py` beside a `pkg/mod/` package) are an error before anything is written, and so is a file whose output would be `callgraph` (rename it, or pass `--no-call-graph`). Names are compared without regard to case, so `A.py` beside `a.py`, or `CallGraph.py`, is refused too: case-insensitive file systems such as the macOS and Windows defaults would overwrite one output with the other. Functions in one file whose names differ only in case (`Foo` and `foo`) give a warning, because their files overwrite each other on case-insensitive file systems such as the macOS and Windows defaults; the exit code is not affected.

The output tree is never written through a link, since a checkout can ship its own `flowcharts/`. If `OUTDIR` or a directory below it is a symbolic link (or a Windows junction), nothing is written there and the run exits with an error; pass the link's real path with `-o` to write there anyway. Each directory is checked when it is first used, so this does not protect against another user who can replace directories in `OUTDIR` during the run: don't write to a directory that people you don't trust can change. Each output file is written to a new temporary file and then moved into place, so an existing link or hard link at that name is replaced, not followed, and a failed write leaves the previous file intact. A file named on the command line whose output name would be `.` or `..` (on Python 3.12 and 3.13, `..py` and `...py`) is an error; rename it.

File names are taken as they are, including ones that are not valid UTF-8 or that contain newlines or control characters (possible on Linux and macOS). The JSON `source` field writes undecodable bytes as `\udcff`-style escapes, so reading the JSON back gives the original name. Chart labels and messages show such bytes as `\xff` and other characters that are not printable as escapes such as `\n` or `\x1b`, so a file name cannot break a line or send control sequences to the terminal. A file whose declared encoding decodes to text that is not valid Unicode (for example a lone surrogate from `raw_unicode_escape`) is reported as unreadable, and the rest of the run continues.

Python methods are named `Class.method` and nested functions `outer.inner`. Go methods are named `Receiver.Method` (stripping `*` and generic type parameters), and duplicate definitions such as multiple `init()` functions in one file get `@L<line>` suffixes (`init`, `init@L25`).

### Call graphs

Every chart's JSON lists its calls: the node each call is written in, the callee text, the candidate targets, and the `target` chart in this run when one matches. `OUTDIR/callgraph.<ext>` draws one node per chart and one edge per caller/callee pair, clustered by file. With `--function`, it shows only the selected charts.

Calls are resolved statically. For **Python**, this covers names defined in the file (innermost function scope first), `self.method()` and `cls.method()` inside a class, `Class.method()`, and `import` / `from … import` (absolute and relative) into other files of the same run. Module names come from the walked paths, so walk the import root: `flowcharts src/` (not `src/mypkg/`) for a `src` layout.

For **Go**, sibling `.go` files in the same directory share one package `module_name` (external `*_test` packages are isolated from the package under test), so unqualified calls resolve across files in the same package. Receiver method calls (`r.Method()`), standard and aliased imports (matched by longest path suffix without reading `go.mod`, stripping `/vN` major-version suffixes for default aliases), and generic call instantiations are resolved; parameters and named returns shadow package/import names.

Not resolved in Python: shadowing by local assignment or `for`/`with`/`except` targets, inheritance, decorators that replace functions, `getattr` and other dynamic calls, star imports, `global`/`nonlocal` rebinding, and calls through instance attributes other than `self.method`/`cls.method`. Not resolved in Go: interface dispatch, embedded-struct method promotion, dot imports, and calls through arbitrary local variables or struct fields. Unresolved calls are still listed, with no target. To keep crafted files from exhausting memory, a call through imports gets at most 32 candidates, and imported paths and attribute chains longer than 256 characters are not resolved.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Success (a file named on the command line with nothing to chart, or a directory with no source files, only produces a warning) |
| 1 | A function was skipped because of a syntax error or the size limit (a warning names it; the other functions are still written), a file could not be read or decoded, an output file could not be written, a picture could not be rendered (Graphviz failed, or took longer than 5 minutes), a directory could not be read, an unknown `--function`, or two inputs would write the same outputs |
| 2 | SVG/PNG requested but Graphviz `dot` is not installed (other formats are still written) |

## Desktop app (preview)

A C++ / Qt Widgets app browses the charts of a run. It opens files and directories, shows
native interactive flowcharts and the call graph, lists each chart's callers and callees,
links nodes to their source lines, and re-parses the run when you save a file. The Python
analysis engine is unchanged: it runs in a separate worker behind a versioned interface, ready
for a future C++ replacement. The app replaces the browser explorer, `flowcharts explore`,
which has been removed.

```bash
uv sync
cmake -S desktop -B build/desktop -DCMAKE_BUILD_TYPE=Release
cmake --build build/desktop --parallel
./build/desktop/flowcharts-desktop src/
```

It takes the chart options of the command line (`--variables`, `--no-parameters`,
`--no-returns`, `--no-module`, `--max-label N`, `--exclude GLOB`). Building it requires Qt 6
development files, a C++17 compiler, CMake, and the existing `uv`/Graphviz setup.

Portable packages need neither Python nor Qt, only Graphviz: a ZIP for Windows and a `.tar.gz`
for Linux, each with the app, its Qt libraries and a frozen copy of the engine. CI builds them
for every change (the **Desktop** workflow's `flowcharts-desktop-Windows` and
`flowcharts-desktop-Linux` artifacts). This is still a preview.

See [`desktop/README.md`](desktop/README.md) for Linux/Windows builds, packaging, controls,
tests and remaining work, and [`docs/desktop-protocol.md`](docs/desktop-protocol.md) for the
replaceable engine interface.

## How code maps to the chart

| Shape | Used for |
|---|---|
| oval | start (`def …`, `func …`) and end |
| box | statements, `try`, `except …`, `finally`, `with …`, nested `def`/`class`, Go `defer`/`go`/`ch <- v`/`goto` |
| diamond | `if`, `match`, Go `switch` / type `switch` / `select` (edges `True`/`False`, `case …`, `default`, `no match`) |
| hexagon | `for`/`while`, Go `for` / `for … range` (edges `next`/`done`, `True`/`False`) |
| parallelogram | `return` |
| octagon | `raise`, Go `panic(…)` |

`break`/`continue` inside Python `try … finally` pass through a copy of the finally body (labelled `finally (break)` / `finally (continue)`) on their way to the loop exit or head. In Go, `break`/`continue` support labels and `break` inside `switch`/`select` exits that branch; `fallthrough` connects an expression-switch arm directly into the next arm's body.

### Syntax errors

A function that does not parse is skipped with a warning such as `mod.py:12: warning: syntax error in 'broken'; function skipped`, and every other function in the file is still charted. A syntax error outside every function gives `warning: syntax error outside functions; nearby code may be missing`, and the file gets no module chart. A top-level `break`/`continue` outside a loop skips only the module chart (`warning: syntax error in module code; module chart skipped`). Any of these warnings makes the exit code 1. `--function` accepts skipped names, so selecting only valid functions gives exit 0.

### Size limits

A source file larger than 8 MiB is not read, because parsing takes far more memory than the file itself: it is reported with `big.go: error: file is larger than 8 MiB`, the rest of the run continues, and the exit code is 1. The limit is per file; a run of very many files still needs memory for all of them.

Each `finally` body is drawn once for every way out of its `try`, so cleanup nested inside cleanup multiplies a chart's size. A chart is cut off at 10,000 nodes or 40,000 edges: that function is skipped with `mod.py:3: warning: 'f' is too large to chart (more than 10000 nodes); function skipped` (or `more than 40000 edges`) (or the module chart with `warning: module code is too large to chart …; module chart skipped`), and the rest of the file is still charted. Real code stays far below the limit; the largest function among 56,000 charts of an installed Python library has 517 nodes. Like the other skip warnings, it makes the exit code 1.

### Known simplifications

- Handlers are assumed to catch whatever reaches them, so the uncaught path out of a `try` that has handlers is not drawn.
- Class bodies are charted only through their methods.
- Go `defer` statements are charted as process steps where written (with their calls recorded in the call graph), rather than duplicating deferred bodies onto every `return` / `panic` exit.
- Go `goto` statements are charted as process steps (the CFG engine models structured control flow).
- Go anonymous `func` literals are not charted as separate function charts (consistent with Python `lambda`).
- Go syntax validation uses tree-sitter `ERROR`/`MISSING` nodes (Go has no Python-stdlib equivalent of `ast.parse`).
- Call resolution is static and best-effort (see "Call graphs").

## Development

```bash
uv run pytest          # tests
uv run ruff check      # lint
uv run ruff format     # format
uv run pyright         # type check
ctest --test-dir build/desktop --output-on-failure   # desktop app tests, after building it
```

A rewrite of the engine in Rust is in development in `crates/flowcharts` and will replace the Python one later. It writes the same JSON, and no other format yet: `cargo run --release -- PATH -o OUTDIR`. It checks syntax with tree-sitter only, so it charts some invalid Python that the current engine skips.

[`TESTING.md`](TESTING.md) is the manual test plan for the CLI, the desktop app and the release packages on Linux and Windows.

The architecture is frontend (tree-sitter, Python and Go) → language-neutral CFG engine → IR → backends (JSON, Graphviz, Mermaid). See `AGENTS.md` for the architecture and project rules.

## License

[MIT](LICENSE)
