# Go Language Frontend — Implementation Plan

## Goal

Add Go (`.go`) as the second supported language in `pyflowcharts` across the CLI, call graph, and Qt desktop app while preserving the existing architecture:

- **No `SCHEMA_VERSION` bump**: reuse `Document`, `FunctionChart`, `Node`, `Edge`, `Call`, and `CallRef` in `src/pyflowcharts/ir.py` (`SCHEMA_VERSION = 3`).
- **No `Frontend` protocol break**: implement `GoFrontend` against `Frontend.parse(source, path, options, key)` in `src/pyflowcharts/frontends/base.py`.
- **Strict layering**: `tree-sitter-go` and all Go-specific logic live strictly under `src/pyflowcharts/frontends/go/`. Any additions to `src/pyflowcharts/cfg/` or `src/pyflowcharts/calls.py` remain language-neutral.
- **Focused modules**: keep files under ~300 lines, mirroring the structure of `src/pyflowcharts/frontends/python/`.

---

## Milestone Overview

| Milestone | Scope | Primary Areas Touched |
|---|---|---|
| **M1** | Language-neutral CFG extensions (`switch`/`select` `break`, labeled `break`/`continue`, `fallthrough`) | `src/pyflowcharts/cfg/`, `tests/test_builder.py` |
| **M2** | Go frontend skeleton, parsing, function/method discovery, validation, core statements | `pyproject.toml`, `src/pyflowcharts/frontends/go/`, `src/pyflowcharts/frontends/__init__.py` |
| **M3** | Complete Go control flow (`switch`, type `switch`, `select`, labels, `fallthrough`, edge cases) | `src/pyflowcharts/frontends/go/statements.py`, Go CFG tests |
| **M4** | Go call resolution, multi-file package linking, call graphs | `src/pyflowcharts/calls.py`, `src/pyflowcharts/frontends/go/calls.py` & `imports.py` |
| **M5** | CLI, mixed-language runs, Qt desktop app & frozen-engine packaging | `src/pyflowcharts/inputs.py`, `desktop/src/mainwindow.cpp`, `desktop/packaging/` |
| **M6** | Documentation, fixtures, manual test plan, full quality gate | `README.md`, `AGENTS.md`, `TESTING.md`, `tests/fixtures/` |

Each milestone is intended to land as its own feature branch (`feat/go-m1-...`, etc.) with small Conventional Commits and passing CI checks.

---

## Architecture & Key Design Decisions

### Proposed Frontend Layout

Mirror `src/pyflowcharts/frontends/python/` under `src/pyflowcharts/frontends/go/`:

```text
src/pyflowcharts/frontends/go/
├── __init__.py       # exports GoFrontend
├── frontend.py       # GoFrontend implementing Frontend protocol
├── source.py         # UTF-8 decoding, tree-sitter-go parser, source_text(), location()
├── discovery.py      # functions, methods, receivers, generics, parameters, returns, qualnames
├── validate.py       # tree-sitter ERROR/MISSING per-function and outside-function diagnostics
├── statements.py     # Go AST -> cfg.model Stmt converter + signature labels
├── imports.py        # Go import bindings (standard, aliased, blank, dot) and candidate generation
└── calls.py          # Go package identity, call_roots(), scope/receiver/import Resolver
```

### Go → IR Mapping

| Go Construct | IR / CFG Representation | Notes |
|---|---|---|
| `func f(a, b int) error` | `FunctionChart(qualname="f", is_async=False)` | Grouped params expand to `a: int`, `b: int` (`ParamKind.POSITIONAL_ONLY`); `...T` uses `ParamKind.VAR_POSITIONAL`. |
| `func (s *Srv) Handle(...)` | `FunctionChart(qualname="Srv.Handle")` | Strip `*` and generic type parameters (`Srv[T]` → `Srv`) from qualname; no `:` in node IDs. |
| Multiple `init()` in one file | `init`, `init@L25`, … | Same `@L<line>` disambiguation pattern as Python duplicate definitions. |
| Top-level code | `Document.module = None` | Go has no arbitrary top-level executable statements (`init()` functions are charted as functions). |
| Assignments (`:=`, `=`, `+=`, `var`) | `Step(..., hidden=not calls_in_value)` | Follows `--variables` and the reveal rule, matching Python. |
| `if init; cond { ... } else ...` | Optional init `Step` + `Branch("if cond")` | For `else if init; cond`, the init `Step` sits inside the `False` arm before the nested `Branch`. |
| `for init; cond; post {}` | `Loop("for init; cond; post", enter="True", exit="False")` | Infinite `for {}` and `for true {}` use `exit=None`. |
| `for k, v := range xs {}` | `Loop("for k, v := range xs", enter="next", exit="done")` | Matches Python `for` edge labels. |
| `switch` / type `switch` | `Branch(..., breakable=True)` | Each `case` is an `Arm`; `default:` is an `Arm("default", ...)` with `default=None`; without `default:`, `default="default"`. Optional init is a preceding `Step`. |
| `select` | `Branch("select", breakable=True)` | Without `default:`, `select` blocks until a case is ready, so `default=None`. |
| `break [label]` / `continue [label]` | `Break(loc, label)` / `Continue(loc, label)` | Targets innermost loop or breakable `Branch`, or matching labeled ancestor. |
| `fallthrough` | `Fallthrough(loc)` | Routes arm exit frontier into the next `Arm`'s body inside `Branch`. |
| `return [vals]` | `Terminal(NodeKind.RETURN, ...)` | Respects `--no-returns`; bare `return` labels `"return"`. |
| `panic(...)` (call statement) | `Terminal(NodeKind.RAISE, ...)` | Octagon terminal node ending the path; still records call site. |
| `defer ...` | `Step("defer ...", calls=...)` | Shown in reading order; deferred call still appears in the call graph (see simplifications). |
| `go ...`, `ch <- v`, `i++`, `i--` | `Step(...)` | Standard process nodes; `go f()` records the call to `f`. |
| `goto label` | `Step("goto label")` | Structured CFG simplification (see below). |

### Planned Simplifications (to Document in `AGENTS.md` & `README.md`)

- **`defer`**: Charted as a regular `Step` where written (with its call linked in the call graph), rather than duplicating deferred bodies onto every `return` / `panic` path. Conditional and loop-scoped `defer` cannot be modeled statically with lexical `finally`, and Go functions frequently combine multiple `defer`s with many early `if err != nil { return err }` exits, which would inflate charts.
- **`goto`**: Charted as a `Step` (the shared CFG engine models structured control flow, not arbitrary jumps).
- **Anonymous function literals (`func(...) { ... }`)**: Not charted as separate `FunctionChart`s in the initial release (consistent with Python `lambda`); calls inside top-level statements remain visible or can be revisited later.
- **Syntax validation**: Uses tree-sitter `ERROR`/`MISSING` nodes (Go has no Python-stdlib equivalent of `ast.parse`).
- **Call resolution**: Static and best-effort (no interface dispatch, no method-set promotion through embedded structs, no `go.mod` parsing—uses import-path suffix candidates instead).

---

## Detailed Milestones

### Milestone 1 — Language-Neutral CFG Engine Extensions

**Objective:** Add the small, language-neutral control-flow primitives that Go (and future languages such as Rust, C, JS, or Java) need in `src/pyflowcharts/cfg/`, without changing any existing Python behavior.

**Tasks:**
1. Extend `src/pyflowcharts/cfg/model.py`:
   - Add `label: str | None = None` and `breakable: bool = False` to `Branch`.
   - Add `label: str | None = None` to `Loop`.
   - Add `label: str | None = None` to `Break` and `Continue`.
   - Add `Fallthrough(loc: SourceLocation)` to `Stmt`.
2. Extend `src/pyflowcharts/cfg/builder.py` (and `finally_.py` if needed for labeled transfers through `finally`):
   - Maintain a stack of break targets (`Loop` and `breakable=True` `Branch`), each recording its optional `label` and `breaks` frontier, plus loop targets for `continue`.
   - Route unlabeled `Break` to the innermost break target (loop or breakable branch); route labeled `Break` to the innermost matching labeled break target; raise `StrayLoopTransfer("break", loc)` if none matches.
   - Route unlabeled `Continue` to the innermost `Loop` (skipping breakable `Branch`es like `switch` inside a `for`!); route labeled `Continue` to the innermost matching labeled `Loop`; raise `StrayLoopTransfer("continue", loc)` if none matches.
   - Support `Fallthrough` inside `_branch`: route the `fallthrough` frontier into the entry of the immediately following `Arm`'s body (skipping the `Branch` decision node); raise `StrayLoopTransfer("fallthrough", loc)` if outside a `Branch` or on the final arm.
   - Ensure `finally_.py` still behaves identically for unlabeled Python `break`/`continue` (existing tests must stay green untouched).
3. Write unit tests first in `tests/test_builder.py`:
   - `break` inside a breakable `Branch` exits the branch, not an enclosing `Loop`.
   - `continue` inside a breakable `Branch` still continues the enclosing `Loop`.
   - Labeled `break` and `continue` across nested loops and switches.
   - Stray/unknown label raises `StrayLoopTransfer`.
   - `Fallthrough` connects arm *i* into arm *i+1* (including chained fallthroughs and empty target arms); stray `Fallthrough` raises.

**Done when:** All new builder tests and all existing Python/desktop tests pass with zero Python output diffs.

---

### Milestone 2 — Go Frontend Core (Parsing, Discovery, Validation & Basic Statements)

**Objective:** Establish `src/pyflowcharts/frontends/go/`, register `.go`, and produce valid JSON, DOT, SVG, PNG, and Mermaid flowcharts for everyday Go functions and methods.

**Tasks:**
1. **Dependency:** Add `tree-sitter-go` to `pyproject.toml`, pinned to a release at least two weeks old (per `AGENTS.md` dependency cooldown rule), and update `uv.lock`.
2. **`source.py`**:
   - Reject null bytes (`SourceError`), decode UTF-8 (stripping UTF-8 BOM if present, normalizing `\r\n`/`\r` to `\n`).
   - Parse with `tree_sitter.Parser(Language(tree_sitter_go.language()))`.
   - Implement `source_text(node)` (strip `comment` leaves, join wrapped lines cleanly without spaces next to brackets/commas/dots, preserve string/raw-string literals verbatim) and `location(node)` (1-based line, byte column, excluding trailing comments).
3. **`discovery.py`**:
   - Discover top-level `function_declaration` and `method_declaration` in source order.
   - Build qualnames: `name` for functions; `{ReceiverType}.{name}` for methods (stripping `*` and generic type arguments `[T, U]` from receiver type); append `@L{line}` on collisions (e.g. multiple `init()` functions).
   - Extract `parameters` (handling grouped types `a, b int`, unnamed params `int`, variadic `...T` → `ParamKind.VAR_POSITIONAL`, others → `ParamKind.POSITIONAL_ONLY`), `returns` (single or parenthesized result list), and `is_async=False`.
   - Build start-node signature labels respecting `options.show_parameters` (e.g., `func f(...)` / `func (s *Srv) Handle(...)` when `show_parameters=False`).
4. **`validate.py`**:
   - Per-function and outside-function validation via tree-sitter `has_error` / `ERROR` / `MISSING` nodes.
   - Skip broken functions with `Diagnostic(path, line, "syntax error in '<qualname>'; function skipped", qualname)` while still charting valid functions in the same file.
   - Report syntax errors outside functions with `OUTSIDE = "syntax error outside functions; nearby code may be missing"`.
5. **`statements.py` (core subset)**:
   - Sequential blocks, variable/const/type declarations, assignments (`short_var_declaration`, `assignment_statement`, `inc_statement`, `dec_statement`) with `hidden` rule (hidden when no call in RHS unless `--variables` or reveal rule).
   - `if_statement` (including optional `initializer` as a preceding `Step`, `else if` chains, and `else` blocks).
   - `for_statement` (C-style `for_clause`, condition-only, infinite `for {}`, and `range_clause`).
   - `return_statement` (respecting `options.show_returns`, bare `return`).
   - `panic(...)` call expression statement → `Terminal(NodeKind.RAISE, ...)`.
   - `defer_statement`, `go_statement`, `send_statement`, expression statements → `Step`.
   - `break_statement` and `continue_statement` (unlabeled in M2).
   - `block` statements (nested `{ ... }`).
6. **`frontend.py` & registration**:
   - Implement `GoFrontend` (`language = "go"`, `extensions = (".go",)`), handling `StrayLoopTransfer`, `ChartTooLarge`, and `RecursionError`/`MemoryError`.
   - Register `GoFrontend()` in `src/pyflowcharts/frontends/__init__.py`.
7. **Tests (TDD):**
   - `tests/test_go_source.py` (UTF-8, BOM, null bytes, invalid UTF-8, comments, multiline formatting, raw strings).
   - `tests/test_go_discovery.py` (functions, pointer/value receivers, generic receivers/functions, grouped/variadic/unnamed params, multi-returns, duplicate `init()`).
   - `tests/test_go_validate.py` (valid file, broken function alongside valid function, top-level error).
   - `tests/test_go_statements.py` (core `flow(chart)` assertions, `--variables`, `--no-parameters`, `--no-returns`).
   - `tests/test_go_frontend.py` (end-to-end `Document`, JSON round-trip, determinism, size limits).
   - Extend `tests/test_frontend.py` and `tests/test_graph_invariants.py` to cover `.go`.

**Done when:** `uv run pyflowcharts example.go` produces valid JSON, DOT, SVG, PNG, and Mermaid charts for core Go constructs, and all tests pass.

---

### Milestone 3 — Complete Go Control Flow

**Objective:** Cover all remaining Go statements and control-flow edge cases using the M1 CFG extensions.

**Tasks:**
1. **`expression_switch_statement`**:
   - Expression switch (`switch x { ... }`), tagless switch (`switch { ... }`), optional init statement (`switch x := f(); x { ... }`).
   - Multi-expression cases (`case 1, 2:`), `default:` arm vs implicit `"default"` fallthrough edge when no `default:` is present.
   - `breakable=True` so `break` exits the `switch`, not an enclosing `for`.
2. **`type_switch_statement`**:
   - `switch v := x.(type) { case int: ... default: ... }` (including optional init statement).
   - `breakable=True`, case labels showing types (`case int`, `case string, []byte`).
3. **`select_statement`**:
   - `communication_case` arms (`case v := <-ch:`, `case ch <- x:`) and optional `default_case`.
   - When no `default:` exists, `Branch.default = None` (since `select` blocks rather than falling through).
   - `breakable=True`.
4. **Labeled statements & jumps**:
   - `labeled_statement` wrapping `for`, `switch`, `type_switch`, or `select` attaches `label` to the resulting `Loop`/`Branch`.
   - Labeled `break Label` and `continue Label`.
   - Labeled statement on non-loop/non-switch (e.g. a `goto` target): unwrap and emit inner statement; `goto_statement` emits `Step("goto Label")`.
5. **`fallthrough_statement`**:
   - Emit `Fallthrough(loc)` inside `expression_case`; validate stray `fallthrough` (outside switch or in last arm) via `StrayLoopTransfer` → skipped function warning.
6. **Edge cases & polish**:
   - Nested blocks inside `if`/`for`/`case`.
   - Empty `case` bodies (must still exit cleanly without dangling edges).
   - Constant-true `for true {}` → `exit=None` (matching Python `while True`).
   - Unreachable code after `return`/`panic`/`break`/`continue` (verify frontier stays empty, no spurious edges).
7. **Tests (TDD):**
   - Expand `tests/test_go_statements.py` (or add `tests/test_go_cfg_switch_select.py` to keep test files focused) with `flow(chart)` assertions for every case above, including labeled `break`/`continue` across nested `for`/`switch`/`select` and `fallthrough` chains.

**Done when:** Every Go statement kind in `tree-sitter-go` is explicitly handled and covered by `flow(chart)` tests.

---

### Milestone 4 — Go Call Resolution, Multi-File Package Linking & Call Graphs

**Objective:** Populate `Call` and `CallRef` in Go charts and link intra-file, same-package (multi-file), and cross-package calls into the run's call graph.

**Tasks:**
1. **Multi-file package linking in `src/pyflowcharts/calls.py`**:
   - Currently `link()` and `resolved_edges()` drop any `module_name` shared by more than one document (`names[doc.module_name] == 1`).
   - Update `calls.py` to index by unique `(doc.module_name, chart.qualname)` pairs instead of unique `doc.module_name`, so multiple `.go` files in the same package (sharing `module_name`, defining distinct functions) link cleanly—matching what `desktop/src/workspace_calls.cpp` (`Workspace::addCallTarget`) already does.
   - Keep ambiguous duplicate `(module_name, qualname)` entries unindexed so linking remains order-independent and fails safe.
   - Review and update `tests/test_calls.py` (confirm existing duplicate-target tests still pass and add tests for multi-file packages with distinct functions).
2. **Go package naming (`frontends/go/calls.py`)**:
   - Derive `Document.module_name` from `key` (NFC-normalized) and the file's `package` clause:
     - Single file (`key` has no parent dir): use the `package` name (e.g. `main`, `auth`).
     - Directory walk (`key` has parent dir, e.g. `internal/auth/login`): use `internal/auth` when the `package` name matches or is standard; if the file declares an external test package (e.g. `package auth_test` inside `internal/auth/`), disambiguate (e.g. `internal/auth_test`) so external tests do not share scope with `package auth`.
3. **Go import table (`frontends/go/imports.py`)**:
   - Parse `import_declaration` / `import_spec` (single and grouped):
     - Standard: `import "github.com/org/repo/internal/auth"` → binds `auth` (last path segment; note `v2`/`v3` major-version suffix handling if desired, or last non-`vN` segment).
     - Aliased: `import a "github.com/org/repo/internal/auth"` → binds `a`.
     - Blank: `import _ "..."` → ignored (side-effect only).
     - Dot: `import . "..."` → document as unsupported (like Python `from x import *`).
   - For a call `pkg.Fn()` through an import `"a/b/c/pkg"`, emit suffix candidates longest-first:
     `CallRef("a/b/c/pkg", "Fn")`, `CallRef("b/c/pkg", "Fn")`, `CallRef("c/pkg", "Fn")`, `CallRef("pkg", "Fn")`.
     This resolves intra-repo Go imports cleanly without reading `go.mod` inside `Frontend.parse`.
4. **Go call extraction & resolution (`frontends/go/calls.py`)**:
   - Implement `call_roots(stmt)` specifying which subtrees each Go statement owns (e.g., `if` owns condition/init, `for` owns header clauses, `switch`/`select` owns tag/case expressions, `defer`/`go` own their call expression, `return` owns returned expressions—never descending into child bodies or nested `func_literal` bodies owned elsewhere).
   - Extract every `call_expression` in pre-order (including generic instantiations `Fn[T](x)` → callee `Fn`).
   - Candidate resolution order:
     1. Parameter shadowing check: if the first identifier matches a function parameter name, stop (do not mislink to a package function of the same name).
     2. Receiver method calls: inside `func (r *T) M()`, `r.Other()` emits `CallRef(own_package, "T.Other")`.
     3. Unqualified calls `f()`: emit `CallRef(own_package, "f")` (links both same-file and sibling-file functions in the same Go package!).
     4. Qualified calls `alias.Fn()`: emit import candidates from `imports.py`.
   - Record calls on `Step`, `Branch`, `Loop`, and `Terminal` nodes in `statements.py`.
5. **Tests (TDD):**
   - `tests/test_go_calls.py`: same-file calls, receiver calls (pointer/value/generic), parameter shadowing, aliased/standard/blank/dot imports, generic call instantiations, `defer`/`go`/`panic` calls, multi-file same-package linking, cross-package suffix linking, external `_test` package isolation.
   - Extend `tests/test_callgraph.py` with a multi-file Go call graph test (DOT and Mermaid).

**Done when:** Multi-file Go repositories produce accurate JSON `calls`/`target` fields and clustered `callgraph.<ext>` outputs.

---

### Milestone 5 — CLI, Mixed-Language Runs & Desktop / Packaging Integration

**Objective:** Make Go work seamlessly everywhere the user runs `pyflowcharts`—CLI, directory walks, mixed Python+Go trees, the Qt desktop app, and frozen release packages.

**Tasks:**
1. **Directory walking & CLI (`inputs.py`, `cli.py`)**:
   - Add `"vendor"` to `_SKIPPED_DIRS` in `src/pyflowcharts/inputs.py` so vendored Go dependencies are skipped during directory walks (like `__pycache__`).
   - Verify CLI behavior on `.go` files and mixed `.py` + `.go` directories:
     - `--function`, `--variables`, `--no-parameters`, `--no-returns`, `--no-module`, `--exclude '*_test.go'`, `--max-label`.
     - Output key collision handling when `foo.py` and `foo.go` sit in the same directory (`collision_error` should fail cleanly before writing).
     - Deterministic output across repeated runs.
2. **Qt Desktop App (`desktop/`)**:
   - Update `desktop/src/mainwindow.cpp` file dialog filter from `"Source files (*.py);;All files (*)"` to include Go: `"Source files (*.py *.go);;Python (*.py);;Go (*.go);;All files (*)"`.
   - Verify the desktop worker (`src/pyflowcharts/desktop/workspace.py`) discovers, parses, live-reloads, and links `.go` files and multi-file Go packages (navigation to callers/callees in `workspace_calls.cpp`).
   - Add tests in `tests/test_desktop_worker.py` and `tests/test_desktop_workspace.py` with `.go` inputs; build and run `ctest --test-dir build/desktop --output-on-failure`.
3. **Frozen engine packaging (`desktop/packaging/`)**:
   - Add `"tree-sitter-go"` to `PACKAGES` in `desktop/packaging/freeze_engine.py`.
   - Update `desktop/packaging/THIRD-PARTY-NOTICES.txt`.
   - Verify `tests/test_packaging.py` and test freezing the engine (`uv run --group packaging python desktop/packaging/freeze_engine.py`) + running `desktop/packaging/smoke_test.py` on a `.go` file.
4. **Tests:**
   - Extend `tests/test_cli.py`, `tests/test_inputs.py`, `tests/test_pipeline.py`, `tests/test_desktop_worker.py`, `tests/test_desktop_workspace.py`, and `tests/test_packaging.py`.

**Done when:** CLI, desktop app (dev and frozen), and all Python + C++ test suites pass on `.go` and mixed `.py`/`.go` workspaces.

---

### Milestone 6 — Documentation, Fixtures & Final Quality Gate

**Objective:** Bring docs, examples, and quality gates fully up to date.

**Tasks:**
1. Add representative Go fixture files under `tests/fixtures/` (e.g., control flow, multi-file package, syntax errors) for integration and invariant tests.
2. Update `README.md`:
   - Mention Python and Go support, `.go` discovery, Go shape/edge mapping, Go call-graph resolution rules and simplifications, and `--exclude '*_test.go'` / `vendor/` tips.
3. Update `AGENTS.md`:
   - Document `frontends/go/` in the Architecture section, Go dependency notes (`tree-sitter-go`), and Go-specific entries under Known Simplifications.
4. Update `TESTING.md`:
   - Add manual verification steps for Go files/directories in the CLI and desktop app.
5. Run the complete verification checklist:
   - `uv run pytest`
   - `uv run ruff check`
   - `uv run ruff format --check`
   - `uv run pyright`
   - `cmake -S desktop -B build/desktop -DCMAKE_BUILD_TYPE=Release && cmake --build build/desktop --parallel && ctest --test-dir build/desktop --output-on-failure`
   - Format any touched C++ with `desktop/.clang-format`
   - CodeScene `code_health_review` on changed files and `pre_commit_code_health_safeguard`

---

## Confirmed Decisions

1. **`calls.py` uniqueness rule (M4):** Index by unique `(module_name, qualname)` pairs instead of unique `module_name` (matching `desktop/src/workspace_calls.cpp`). Duplicate `(module_name, qualname)` entries stay unindexed.
2. **`vendor/` directory skipping (M5):** Add `"vendor"` to `_SKIPPED_DIRS` in `src/pyflowcharts/inputs.py`.
3. **`panic(...)` node kind (M2):** Map standalone `panic(...)` statements to `NodeKind.RAISE` (octagon terminal).
4. **`defer` and anonymous `func` literals (M2/M3):** Chart `defer` as a `Step` (with call tracking) and leave anonymous `func` literals unexpanded in the initial Go release.
