# AGENTS.md

Instructions for AI coding agents (and humans) working in this repository.

## Project

`flowcharts` is a CLI that turns each function in Python or Go source files or directories into a control-flow flowchart, plus a module-level chart for Python files whose top level does work, and draws one call graph per run. It outputs JSON, DOT, SVG, PNG and Mermaid, and a Qt desktop app (`desktop/`) shows the same charts and updates as files change. The JSON is the stable, machine-readable format.

When behaviour is unclear, the README and the tests describe the intended behaviour. If the code and the documentation disagree, raise it rather than silently picking one.

## Commands

Use `uv` for everything. Don't call `pip` or bare `python`/`pytest`.

```bash
uv sync                                  # install dependencies (incl. dev group)
uv run pytest                            # run all tests
uv run pytest tests/test_cli.py -v       # run one test file
uv run ruff check                        # lint
uv run ruff format                       # format
uv run pyright                           # type check (src and tests)
uv run flowcharts PATH -o OUTDIR       # run the CLI (files or directories)
cmake -S desktop -B build/desktop -DCMAKE_BUILD_TYPE=Release  # Qt 6 desktop preview
cmake --build build/desktop --parallel
ctest --test-dir build/desktop --output-on-failure           # native GUI tests
uv run --group packaging python desktop/packaging/freeze_engine.py  # frozen engine for a package

cargo test                               # Rust engine tests
cargo clippy --all-targets -- -D warnings   # lint
cargo fmt                                # format
cargo build --release                    # needed by the comparison below
uv run python tools/compare_engines.py PATH...  # chart PATH with both engines, print differences
```

SVG/PNG output needs the system Graphviz `dot` binary (`sudo apt install graphviz`). Tests that need it are skipped when it's missing.

## Architecture

```
source file ──► Frontend (per language) ──► cfg (shared engine) ──► IR (Document) ──► Backends
                 frontends/python/           cfg/model.py            ir.py             serialize.py (json)
                 frontends/go/               cfg/builder.py                            backends/dot.py (dot/svg/png)
                 (tree-sitter adapters)      cfg/finally_.py                           backends/mermaid.py
                                                                                       backends/callgraph.py
```

Between parsing and the backends, `calls.py` links the calls of every document in the run.

- `src/flowcharts/ir.py`: language-neutral dataclasses (`Document`, `Chart`, `FunctionChart`, `Node`, `Edge`, `Call`, `CallRef`, …). This is the contract between frontends and backends.
- `src/flowcharts/cfg/`: the language-neutral statement model (`Step`, `Branch`, `Loop`, `Try`, …) and the chart builder (frontier walk, node IDs, reveal rule, `finally` copies). Frontends produce the model; the builder produces nodes and edges.
- `src/flowcharts/frontends/`: the `Frontend` protocol (`parse(source, path, options, key=None) -> ParseResult`, a document plus warnings and `source_text`, the decoded text the frontend charted, so nothing else decodes bytes; `key` is the output key the module name comes from) and an extension-based registry. `python/` parses with `tree-sitter-python`, validates each function with `ast.parse`, and converts statements into the model. Functions with syntax errors are skipped with a warning. `python/module.py` decides whether a file's top level does work and builds its module chart. `python/calls.py` finds each statement's calls and their candidate targets (scopes and imports), with the import tables in `python/imports.py`. `python/statements.py` converts statements, using node queries from `python/nodes.py` and the match-pattern check in `python/patterns.py`. `go/` parses `.go` files with `tree-sitter-go`: `source.py` handles UTF-8/BOM decoding, label text and locations; `discovery.py` finds functions, methods, receivers, generics, parameters, returns and package names; `validate.py` reports tree-sitter `ERROR`/`MISSING` diagnostics; `nodes.py` holds AST queries and shadowed built-in tracking; `statements.py` converts Go statements (`if`, `for`, `range`, `switch`, type `switch`, `select`, labels, `fallthrough`, `defer`, `go`, `panic`, `goto`); `imports.py` parses Go imports and builds suffix candidates; `calls.py` derives package module names and resolves calls; `frontend.py` ties them together.
- `src/flowcharts/calls.py`: the language-neutral linker; sets each call's `target` against unique `(module_name, qualname)` pairs across all documents of the run (so multi-file packages link cleanly while duplicate pairs fail safe).
- `src/flowcharts/backends/`: renderers that depend only on the IR. `callgraph.py` draws the run's call graph. `dot_runner.py` runs Graphviz `dot` with a time limit, for the CLI's pictures and the desktop layout.
- `src/flowcharts/inputs.py`: expands path arguments (directory walk skipping `__pycache__` and `vendor`, `--exclude`), deduplicates them, assigns each file its output key and checks for output collisions.
- `src/flowcharts/output.py`: writes each document under its output key in the selected formats, and the call graph as `OUTDIR/callgraph.<ext>`.
- `src/flowcharts/pipeline.py`: `parse_all` parses and links the inputs of a run; shared by the CLI and the desktop worker. It prints nothing.
- `src/flowcharts/cli_options.py`: the chart options, their validators and the exit codes; the desktop worker reuses its `--exclude` check.
- `src/flowcharts/cli.py`: argument parsing, `--function` selection, warnings and exit codes.
- `desktop/`: C++17 / Qt >= 6.4 Widgets desktop preview, built with CMake. Native graph items use Graphviz geometry; the GUI has no browser or HTTP dependency. Semantic navigation lives in `workspace.*`; rendering in `drawing.*`, `graphlayout.*` and `graphview.*`; application coordination in `mainwindow.*` / `mainwindow_data.cpp`.
- `src/flowcharts/desktop/`: persistent Python worker adapter for the desktop GUI. `workspace.py` holds the run: on each `refresh()` it checks whether the files changed (fingerprint of paths, keys and `stat()`, plus an open-probe for files that failed to read), waits for writes to settle, re-parses the whole run with the existing pipeline and publishes an immutable, numbered snapshot. `worker.py` serves the protocol and `layout.py` asks Graphviz for geometry. Its separately versioned stdin/stdout JSON-lines contract is in `docs/desktop-protocol.md`, so a C++ analysis engine can replace it later. Layout remains outside the IR. Release packages freeze it with PyInstaller (`desktop/packaging/`, see `desktop/README.md`).

### Rust engine (in development)

`crates/flowcharts` is a rewrite of the engine in Rust that will replace the Python one, with an egui desktop app to follow in place of the Qt one. Until the switch, the Python engine is the released one and defines the JSON: the two must give byte-identical documents, apart from the differences below. A change to what the charts show goes into both.

It has the same pipeline and layers as the Python engine (`frontends/`, `cfg/`, `ir.rs`, `calls.rs`, `inputs/`, `output.rs`, `pipeline.rs`, `cli.rs`), and the layering rules below apply to it. So far it writes JSON only. What is different:

- tree-sitter is the only parser. `queries/python.scm` and `queries/go.scm` find the functions, classes, calls, imports and syntax errors of a file, and `outline.rs` of each frontend builds its lists from the matches. Prefer extending a query over walking the tree by hand.
- Python syntax errors are the ones tree-sitter reports (`ERROR`/`MISSING` nodes), plus a `break` or `continue` with nowhere to go (`cfg/transfers.rs`). Some code that `ast.parse` rejects, such as a `try` without handlers, is therefore charted as written. Valid code that the grammar cannot read is skipped by both engines, but the Rust one calls it a syntax error where the Python one says "unsupported syntax".
- Functions nested more than 1,000 levels deep are skipped with a warning (`MAX_NESTING`).

`tests/cases/*.json` holds sources with their expected documents and warnings, recorded from the Python test suite. After an intended change, run `UPDATE_CASES=1 cargo test --test cases` and review the diff.

## Rules

**Layering**
- Backends, the linker and the CLI must not import `ast`, tree-sitter or anything from `frontends/python/` or `frontends/go/`. Language-specific logic lives only in its frontend.
- `src/flowcharts/desktop/` (the Python worker), `pipeline.py` and `cli_options.py` follow the same rule as the CLI: no `ast`, tree-sitter or anything from `frontends/python/` or `frontends/go/`.
- `cfg/` must not import tree-sitter or anything from `frontends/`. It knows nothing about Python.
- Adding a language means adding a frontend module that produces `cfg.model` statements and registering its extensions. No backend or `cfg/` changes should be needed.

**IR and JSON format**
- The IR holds no layout data (no x/y). Layout belongs to Graphviz or the GUI.
- Node IDs follow `{qualname}#start`, `{qualname}#end`, `{qualname}#L{line}C{col}[~suffix]` (duplicated finally bodies add `~break@L{line}C{col}`, `~continue@…`, `~return@…` or `~exception@…` naming the owning `try`), must be unique within a chart, and must never contain `:` (DOT treats it as port syntax). The module-level chart uses the qualname `<module>` (`MODULE_QUALNAME`), which no function qualname can equal.
- Output must be deterministic: the same input gives byte-identical JSON, DOT and Mermaid. No sets, hashes or timestamps in the output order.
- Any change to the JSON shape requires bumping `SCHEMA_VERSION` in `ir.py`, updating `from_json`, and noting it in the README.

**Code style**
- Python ≥ 3.12, full type hints, and `match` statements for AST dispatch.
- For Python, stay within the standard library plus `graphviz`, `tree-sitter`, `tree-sitter-python` and `tree-sitter-go`. Ask before adding a runtime dependency. Pin new dependency versions released at least two weeks earlier; `tree-sitter` 0.26.0 is excluded (it corrupts node positions and segfaults). The Rust crates in `Cargo.toml` and `Cargo.lock` follow the same two rules. Dependabot proposes dependency and action updates weekly with the same two-week cooldown (`.github/dependabot.yml`); CI must pass before one is merged.
- Keep modules focused. If a file grows past roughly 300 lines, propose a split.

**Testing**
- Test-driven: write the failing test first, then the implementation.
- CFG tests assert on `flow(chart)` (a set of `(source_label, target_label, edge_label)` triples, from `tests/conftest.py`) rather than on node IDs or ordering.
- Every new statement type, CLI flag or error path gets a test. Bug fixes start with a test that reproduces the bug.
- `uv run pytest`, `uv run ruff check`, `uv run ruff format --check`, and `uv run pyright` must all pass before committing. For the Rust engine: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, and `tools/compare_engines.py` on `src` and `tests` without differences.
- Native GUI changes also require a CMake build and CTest run (Qt Test, headless `offscreen` plugin). Keep semantic/view-state logic independently testable; Python worker protocol tests live in `tests/test_desktop_worker.py`. Format C++ with `desktop/.clang-format`. Do not rewrite the analysis engine while implementing the desktop UI.

**Git**
- Never commit directly to `main`. Work on a feature branch (`feat/…`, `fix/…`).
- Make small commits, one logical change each, with Conventional Commit messages (`feat:`, `fix:`, `test:`, `docs:`, `refactor:`).
- Don't commit generated output (`flowcharts/`, `*.svg`/`*.png` outside `docs/`).

## CodeScene

After changing code, run `code_health_review` on the changed files. If Code Health drops, fix the issues, run the review again, and use `code_health_score` to confirm the result. Before finishing, run `pre_commit_code_health_safeguard` and only stop when it passes.

## Known simplifications (not bugs)

- Handlers are assumed to catch whatever reaches them: the uncaught path out of a `try` with handlers is not drawn, and the `try` node itself has no exception edges.
- Only syntax errors are detected (via `ast.parse`), plus `break`/`continue` outside a loop. Other compiler-only errors (duplicate parameters, `await` outside `async`, …) are charted as written.
- Class bodies are charted only through their methods.
- Call resolution is static and best-effort: in Python, shadowing by local assignment or `for`/`with`/`except` targets, inheritance, decorators that replace functions, `getattr` and other dynamic calls, star imports, `global`/`nonlocal` rebinding, and calls through instance attributes other than `self.m`/`cls.m` are not handled. In Go, interface dispatch, embedded-struct method promotion, dot imports, `go.mod` parsing, and calls through arbitrary local variables or struct fields are not handled.
- Go `defer` statements are charted as a `Step` where written (with their calls linked in the call graph), rather than duplicating deferred bodies onto every `return`/`panic` path.
- Go `goto` statements are charted as a `Step` (the shared CFG engine models structured control flow).
- Go anonymous `func` literals are not charted as separate `FunctionChart`s (consistent with Python `lambda`).
- Go syntax validation uses tree-sitter `ERROR`/`MISSING` nodes (Go has no Python-stdlib equivalent of `ast.parse`).
- Files spelled two ways: module names from paths are NFC-normalized, so a decomposed `café.py` on macOS matches `import café`. On Linux, `café.py` precomposed and decomposed can sit side by side; both get the module name `café`, and `calls.link` leaves calls to it unlinked as ambiguous, although only the precomposed file is importable. A tie-break by exact spelling would need a flag on `Document`, so a `SCHEMA_VERSION` bump and a matching change in the desktop app's schema check, which is not worth it for a case that fails safe (nothing is linked wrongly).

## Potential future fixes

None open. List small fixes found in code reviews here, each to be picked up as its own change.
