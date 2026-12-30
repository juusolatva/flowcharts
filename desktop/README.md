# Desktop app (preview)

A C++17 / Qt 6 Widgets application for Linux and Windows. The GUI is native: no browser,
WebView, JavaScript, HTTP server or listening port. It replaces the browser explorer
(`flowcharts explore`), which has been removed.

The analysis engine is **still Python**. It runs in a persistent subprocess, outside the UI
thread. A separately versioned JSON-lines protocol lets a future C++ engine replace that
process without replacing the GUI. See [the protocol](../docs/desktop-protocol.md).

## Build and run

Requirements:

- CMake >= 3.21 and a C++17 compiler.
- Qt >= 6.4, with Widgets; Qt Test is also required unless `BUILD_TESTING=OFF`.
- `uv` and the repository's existing Python dependencies (`uv sync`).
- Graphviz `dot` on `PATH`, with its JSON output plugin (normal desktop Graphviz packages).

On Debian/Ubuntu, the native build dependencies are available as:

```sh
sudo apt install build-essential cmake qt6-base-dev graphviz
```

From the repository root:

```sh
uv sync
cmake -S desktop -B build/desktop -DCMAKE_BUILD_TYPE=Release -DCMAKE_EXPORT_COMPILE_COMMANDS=ON
cmake --build build/desktop --parallel
./build/desktop/flowcharts-desktop src/
```

You can also start with no paths and use **File → Open files / Open folder**. Multiple paths
can be supplied on the command line. The development launcher uses `uv run --project` with
this checkout's absolute path and `--no-sync`; run `uv sync` before launching it. Running the
executable from another directory does not change where its engine comes from: `uv` is found
on `PATH` only (the engine reports an error if it is missing), the worker runs in this
checkout, and Python starts with `-P`, so nothing in the launch directory is imported.
`PYTHONPATH` is still honoured. Source path arguments are relative to the
caller's directory. A replacement engine given with `--engine` runs as given, in the caller's
directory.

### Windows

Install Qt with a matching compiler (for example, Qt's MSVC 2022 x64 kit and Visual Studio's
Desktop development with C++ workload), plus CMake, `uv` and Graphviz. Put `dot.exe` and the
Qt kit's `bin` directory on `PATH`. Configure in a Developer PowerShell/command prompt:

```powershell
uv sync
cmake -S desktop -B build/desktop -A x64 -DCMAKE_PREFIX_PATH="C:/Qt/6.8.3/msvc2022_64"
cmake --build build/desktop --config Release --parallel
./build/desktop/Release/flowcharts-desktop.exe src/
ctest --test-dir build/desktop -C Release --output-on-failure
```

Adjust the Qt path to your installation. CI builds and tests both Linux and Windows; Windows
is not implied to have been tested locally by a successful Linux build.

The engine command can be replaced without rebuilding the GUI:

```sh
./build/desktop/flowcharts-desktop --engine /path/to/engine source/
```

Use repeated `--engine-argument=value` options for arguments (including values beginning with
`-`). The executable must implement desktop protocol v2; this is the seam for the later C++
analysis engine, not a requirement to rewrite it now.

The chart flags of the `flowcharts` CLI set the starting chart options: `--variables`,
`--no-parameters`, `--no-returns`, `--no-module`, `--max-label N` and `--exclude GLOB` (repeat
`--exclude` for several patterns). An invalid value stops the launch with an error, as the CLI does:

```sh
./build/desktop/flowcharts-desktop --no-returns --exclude 'tests/' --exclude '*_pb2.py' src/
```

## Current interactions

- Dockable workspace, calls, source and diagnostics panes.
- Case-insensitive file/function search (`Ctrl+F` or `/`): Up and Down move the highlight over
  the matching charts, Enter opens the highlighted one and Esc ends the search.
- Files in folders built from their output keys, each named after its source file, with its
  functions and skipped functions in line order and the module chart last. Folders and files
  you collapse stay collapsed after a re-parse; a search shows every match.
- Call graph, per-function charts and module charts. When a re-parse removes the open chart, a
  notice takes its place, with Back and Forward leading to its neighbours in the history; the
  chart is shown again if it comes back, and a skipped function is charted once it is fixed.
- Native vector nodes, edges, labels and cluster boundaries, laid out by Graphviz.
- Drag empty canvas space to pan, wheel to zoom, or use Fit / `Ctrl+0` and `Ctrl++` / `Ctrl+-`.
- Select a flowchart node to highlight its source lines and show its line range in the status
  bar; the **Calls** pane then lists what the node calls, each linked target leading to its
  chart. Click a source line to select the smallest covering node in the current chart. A line
  the chart does not cover opens the smallest function around it, or the module chart for
  top-level code, and selects its node.
- Nodes with a linked call have underlined labels. A node's tooltip gives its lines and, when
  double-click leads somewhere, the chart it opens.
- Double-click a call-graph node to open its chart. Double-click a flowchart node to open its
  callee when its resolved calls have exactly one distinct target.
- The **Calls** pane lists the functions that call the open chart (**Called by**) and the
  function charts it calls (**Calls**), naming the file when several files define the same name.
  Press Enter or double-click an entry to open its chart.
- **View → Chart options** toggles variables, parameters, returns and the module chart, and sets
  the label length. A change analyses the files again and keeps the open chart. Exclusions are
  set on the command line only.
- Back/forward chart navigation (`Alt+Left` / `Alt+Right` on typical desktop keymaps).
- Automatic file-change polling and settled re-parsing, including new/deleted directory inputs.
- Retain pan/zoom and surviving node selection when the same chart is redrawn after a save, and
  when a chart comes back after a notice or error took its place.
- Visible parse, read, layout and engine-startup errors. **File → Restart analysis engine**
  recovers from a stopped worker.

## Tests

```sh
uv run pytest tests/test_desktop_worker.py
ctest --test-dir build/desktop --output-on-failure
```

CTest runs headlessly using Qt's `offscreen` platform plugin. It includes protocol framing,
semantic navigation/source mapping, native drawing, view-state retention, subprocess failures,
and a real GUI → Python worker → Graphviz integration test. The integration test skips if
`uv` is unavailable; it otherwise needs the existing Python environment and Graphviz.

For clangd, the repository's `.clangd` points to `build/desktop`. Configure with
`CMAKE_EXPORT_COMPILE_COMMANDS=ON` before requesting C++ diagnostics. Optional formatting:

```sh
clang-format --dry-run --Werror desktop/src/*.cpp desktop/src/*.h desktop/tests/*.cpp
```

### Native coverage (GCC/Linux)

CI runs the same native suites with GCC instrumentation and imports both line and branch
coverage into SonarQube, alongside Python coverage. To reproduce locally:

```sh
uv sync --locked --group native-coverage
cmake -S desktop -B build/coverage -DCMAKE_BUILD_TYPE=Debug -DFLOWCHARTS_COVERAGE=ON
cmake --build build/coverage --parallel
ctest --test-dir build/coverage --output-on-failure
uv run --no-sync gcovr --root . --filter 'desktop/src/' \
  --exclude-unreachable-branches --exclude-throw-branches \
  --sonarqube build/native-coverage.xml --txt build/native-coverage.txt build/coverage
```

Test code is classified separately from production code in SonarQube; native application code
is not excluded from coverage. Windows test reports are also saved as CTest text artifacts.

## Release packages

A package is a folder to unpack anywhere: the app, its Qt libraries and plugins, and the engine
frozen with PyInstaller into `engine/` beside the executable, so it needs neither Python nor
Qt. Graphviz is not included; users install it, as for the CLI's pictures. Windows gets a ZIP
with `flowcharts-desktop.exe` at the top (and the MSVC runtime DLLs beside it), Linux a
`.tar.gz` with `bin/flowcharts-desktop`, whose RUNPATH points at the packaged Qt. The Linux
package runs where its build machine's glibc does (Ubuntu 24.04 in CI, so glibc 2.39 or later)
and uses the X11 platform plugin, through XWayland on Wayland desktops.

Without `--engine`, the app runs `engine/flowcharts-engine` when it sits beside the executable
and this checkout's worker through `uv` otherwise.

To build one, with a Qt of 6.5 or later that is not the system's (the deployment script copies
only Qt libraries from outside the system directories; CI uses Qt 6.8.3 from `aqtinstall`):

```sh
uv sync --group packaging
uv run --no-sync python desktop/packaging/freeze_engine.py
cmake -S desktop -B build/package -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH=/path/to/Qt/6.8.3/gcc_64 \
  -DFLOWCHARTS_PACKAGE=ON -DFLOWCHARTS_ENGINE_DIR=build/engine/flowcharts-engine
cmake --build build/package --config Release --parallel
cpack --config build/package/CPackConfig.cmake -C Release -B build/dist
```

To check it the way CI does, unpack it and run the real-worker integration tests against its
engine, then start the app with only the system `PATH` (under `xvfb-run` on a headless Linux):

```sh
FLOWCHARTS_TEST_APP_DIR=/path/to/unpacked/bin ctest --test-dir build/package -R desktop-integration
uv run --no-sync python desktop/packaging/smoke_test.py /path/to/unpacked/bin/flowcharts-desktop src/flowcharts/cli.py
```

The package's `README.txt` and `THIRD-PARTY-NOTICES.txt` come from `desktop/packaging/`, with
the LGPL/GPL texts for Qt and ICU's licence in `licenses/`; the freeze script writes the
engine's own `THIRD-PARTY-NOTICES.txt` from the licence files of what it bundles, plus
`licenses/tree-sitter-ICU-LICENSE.txt` for the ICU code in tree-sitter, which its wheel leaves out
(a copy of `lib/src/unicode/LICENSE` in the tree-sitter source). Keep the
version in `desktop/CMakeLists.txt` in step with `pyproject.toml`.

## Deliberately not finished yet

There is no installer, AppImage, signing or release upload yet: packages are CI artifacts.

The app also does not yet have source syntax highlighting/editing, export dialogs,
saved sessions or persisted window layout. Python analysis/CFG behavior and IR schema version 3
are unchanged.

Next steps, in the planned order:

1. **AppImage for Linux.** The Linux archive's `bin/`, `lib/` and `plugins/` layout maps onto an
   AppDir with few changes; Graphviz stays outside the package. CI builds and smoke-tests it
   beside the `.tar.gz`.
2. **Release uploads.** Pushing a version tag attaches the Windows ZIP, the Linux archive and
   the AppImage to a GitHub Release, instead of leaving them as short-lived CI artifacts.
3. **Remembered window state.** Reopen with the last window size and dock layout, and
   optionally the last opened paths and chart options.
4. **Export dialogs.** Save the shown chart as SVG, PNG or DOT, reusing the existing backends.
5. **Source syntax highlighting** in the source pane.

The native renderer implements the Graphviz drawing operations used by the existing DOT
backends, not an arbitrary SVG/xdot viewer; unsupported drawing operations are reported rather
than silently omitted.

## Source layout

- `commandline.*`: launcher options and replaceable engine command.
- `engineclient.*`, `protocol.*`: asynchronous, bounded JSON-lines process transport.
- `workspace.*`: semantic document access, stable chart identity and source/call navigation.
- `callindex.*`, `chartref.h`: callers and callees from the snapshot edges; chart identities.
- `drawing.*`, `graphlayout.*`: Graphviz geometry decoding, independent of widgets.
- `graphview.*`: native scene items and canvas interaction.
- `sourceview.*`, `chartbrowser.*`: source gutter/highlighting and filtered chart tree.
- `charttree.*`: folders, files and charts of the chart tree, built from the snapshot entries.
- `callspanel.*`: the open chart's callers and callees.
- `mainwindow.*`, `mainwindow_data.cpp`: application shell and workspace/view coordination.
- `packaging/`: the release package (CMake rules, engine freeze script, smoke test, notices).
- `../src/flowcharts/desktop/`: temporary Python engine adapter, not analysis-engine changes.

Qt API references: [Graphics View](https://doc.qt.io/qt-6/graphicsview.html),
[QProcess](https://doc.qt.io/qt-6/qprocess.html), and
[Qt Test](https://doc.qt.io/qt-6/qttest-index.html). These were checked against the Qt documentation
through Context7 library `/websites/doc_qt_io_qt-6` when implementing the first slice.
