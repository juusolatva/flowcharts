# Manual testing guide

This guide is a basis for testing `flowcharts` by hand on **Linux** and **Windows**: the
`pyflowcharts` command line, the Qt desktop app and the portable release packages. It
complements the automated suites (pytest, CTest, CI) and concentrates on what they cannot see:
real desktops, real file systems, shells, keyboards, displays and clean machines.

The expected results were taken from the code and, for the command line, from runs on Linux.
Where behaviour depends on the platform or could not be checked in advance, the test says
**record**: write down what you see. If a result differs from this guide, check the README
first; if the code, the README and this guide disagree, report it rather than deciding which
one is right.

## Contents

1. [How to use this guide](#1-how-to-use-this-guide)
2. [Environments and what CI already covers](#2-environments-and-what-ci-already-covers)
3. [Setup](#3-setup)
4. [Automated suites as a first check](#4-automated-suites-as-a-first-check)
5. [Command line (`pyflowcharts`)](#5-command-line-pyflowcharts)
6. [Desktop app](#6-desktop-app)
7. [Release packages](#7-release-packages)
8. [Open questions to confirm](#8-open-questions-to-confirm)
9. [Recording results and reporting bugs](#9-recording-results-and-reporting-bugs)

## 1. How to use this guide

- Every test has an ID (`CLI-…`, `APP-…`, `PKG-…`). Use the IDs in notes and bug reports.
- The **L** and **W** columns are for Linux and Windows results: `✓` pass, `✗` fail (with a
  bug link), `–` not applicable, `s` skipped. A `–` already in the table means the test applies
  to the other platform only.
- Commands are written for bash. Where PowerShell differs, the PowerShell form follows on its
  own line or in the platform notes. cmd.exe is mentioned only where it behaves differently. Windows PowerShell 5.1 has no `&&`: use `;` there, or PowerShell 7.
- Run the tests from the fixtures directory (section 3.3) unless a test says otherwise.
- A full pass takes several hours. For a quick check of a change, run the tests marked **★**
  (the smoke set).

## 2. Environments and what CI already covers

### 2.1 Suggested environments

| Platform | Variants worth covering |
|---|---|
| Linux | Ubuntu 24.04 (the package's build base) or Fedora 40+; one **X11** and one **Wayland** session (GNOME or KDE); 100 % and 200 % (or fractional) scaling; light and dark theme |
| Windows | Windows 11 x64 and, if possible, Windows 10 x64; a **standard (non-admin) user**; 100 %, 150 % and 200 % display scaling; light and dark app mode |
| Shells | bash; PowerShell 7 or Windows PowerShell 5.1; cmd.exe for the quoting tests |
| Keyboards | A US layout and a layout that types `/` with Shift (for example Finnish/Nordic, where `/` is Shift+7) |
| Python | 3.12, 3.13 and 3.14 for the CLI (`uv python install 3.12` etc.); the packages are frozen with 3.13 |

### 2.2 Already automated (no need to repeat by hand)

- **Linux CI** runs ruff, pyright and the full pytest suite on Python 3.12, 3.13 and 3.14, plus
  the native GUI tests with coverage (headless, `offscreen` platform).
- **Desktop workflow (Ubuntu 24.04 and Windows Server 2022, Python 3.13, Qt 6.8.3 on Windows)**
  builds the app, runs every CTest suite including the real-engine integration test, and runs
  `tests/test_desktop_worker.py` and `tests/test_desktop_transport.py`.
- **Package job (both OSes)** freezes the engine, builds the ZIP / `.tar.gz`, checks that the
  Windows ZIP has no `bin\` folder and no `opengl32sw.dll`, `D3Dcompiler_47.dll`,
  `dxcompiler.dll` or `dxil.dll`, runs the integration test against the packaged engine and
  checks that the packaged app keeps running for 8 seconds with only the system `PATH`.

### 2.3 Not automated (the focus of this guide)

- Anything a person sees or does: menus, dialogs, mouse, keyboard, focus, drag and zoom.
- Real display servers: X11, Wayland/XWayland, Windows desktop, HiDPI, dark mode, several
  monitors.
- The **full pytest suite on Windows** (CI runs only the two desktop test files there).
- The packages on clean client machines (Windows 10/11, other Linux distributions), from paths
  with spaces or non-ASCII characters, from read-only locations, under SmartScreen and
  antivirus.
- Live refresh on real file systems and editors (NTFS, ext4, network drives, OneDrive).
- Shell quoting (bash, PowerShell, cmd.exe), console encodings, Windows junctions and long
  paths.

## 3. Setup

### 3.1 Prerequisites

| | Linux | Windows |
|---|---|---|
| uv | <https://docs.astral.sh/uv/> (`curl -LsSf https://astral.sh/uv/install.sh \| sh`) | `winget install astral-sh.uv` or the PowerShell installer from the uv docs |
| Graphviz | `sudo apt install graphviz` (Fedora: `sudo dnf install graphviz`) | Graphviz installer from <https://graphviz.org/download/> (tick *Add Graphviz to the system PATH*), `winget install Graphviz.Graphviz` or `choco install graphviz`. Open a **new** terminal afterwards and check `dot -V`; if it fails, add Graphviz's `bin` folder to `PATH` yourself |
| Check Graphviz | `dot -V` and `echo 'digraph{a->b}' \| dot -Tjson` (the desktop app needs the JSON output) | same commands in PowerShell |
| Building the app | `sudo apt install build-essential cmake qt6-base-dev`; Fedora: `sudo dnf install gcc-c++ cmake qt6-qtbase-devel` (CMake ≥ 3.21, Qt ≥ 6.4) | Visual Studio 2022 with *Desktop development with C++*, CMake, Qt 6 MSVC 2022 x64 kit (6.8.3 in CI); put the kit's `bin` and `dot.exe` on `PATH` |
| Packages only | Graphviz, glibc ≥ 2.39, X11 libraries including `libxcb-cursor0` and `libxkbcommon-x11-0` (a desktop install has the rest; a minimal container also needs mesa's libGL/libEGL, fontconfig, freetype, glib and the `libxcb-icccm4`, `-image0`, `-keysyms1`, `-render-util0`, `-shape0`, `-xkb1` libraries) | Graphviz; 64-bit Windows 10 or later |

### 3.2 Getting the software

**From source** (needed for the CLI tests and the development build of the app):

```bash
git clone https://github.com/juusolatva/flowcharts.git && cd flowcharts
uv sync
cmake -S desktop -B build/desktop -DCMAKE_BUILD_TYPE=Release
cmake --build build/desktop --parallel
```

```powershell
# Developer PowerShell for VS 2022
git clone https://github.com/juusolatva/flowcharts.git; cd flowcharts
uv sync
cmake -S desktop -B build/desktop -A x64 -DCMAKE_PREFIX_PATH="C:/Qt/6.8.3/msvc2022_64"
cmake --build build/desktop --config Release --parallel
```

The development build runs the engine from this checkout through `uv`. On Windows it finds
the Qt DLLs only through `PATH` (they are not copied next to
`build\desktop\Release\flowcharts-desktop.exe`).

**Release packages**: open the latest successful run of the **Desktop** workflow on GitHub
(Actions → Desktop), download `flowcharts-desktop-Linux` or `flowcharts-desktop-Windows`
(kept for 14 days) and unpack it, or build one as described in `desktop/README.md` ("Release
packages").

### 3.3 Fixtures

Save this script as `make_fixtures.py` **outside** the checkout and run it with
`uv run --project <checkout> python make_fixtures.py manual-fixtures`. It creates the
`manual-fixtures` directory used throughout this guide. Run it again for a fresh copy (delete
the old directory first; several tests edit or lock files). The script refuses a target that
already exists, so it never writes into files it did not create.

<details>
<summary><code>make_fixtures.py</code></summary>

```python
"""Create the manual-test fixtures: uv run python make_fixtures.py [TARGET]"""

import sys
from pathlib import Path

root = Path(sys.argv[1] if len(sys.argv) > 1 else "manual-fixtures").resolve()
root.mkdir(parents=True)  # a new directory: refuses to write into an existing one


def put(rel: str, text: str | bytes) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    data = text.encode() if isinstance(text, str) else text
    path.write_bytes(data)


put("demo/helper.py", "def util():\n    return 1\n")
put(
    "demo/demo.py",
    '''"""Every statement kind the charts draw."""
from helper import util


def f(a, b: int = 2, *args, **kw) -> int:
    """Docstrings are not drawn."""
    n = 0
    m = util()
    for i in range(a):
        if i == b:
            break
        elif i < 0:
            continue
        else:
            n += i
    else:
        n = -1
    while True:
        try:
            x = g(a)
        except ValueError as e:
            raise RuntimeError("bad") from e
        finally:
            cleanup()
        return x


def g(a):
    with open(a) as fh:
        return fh.read()


def h(v):
    match v:
        case 1:
            return "one"
        case [x, y] if x:
            return "pair"


def cleanup():
    pass


async def fetch(x, /, y=1, *, z):
    async with session() as s:
        async for item in s:
            value = 1
            return item


def session():
    return None


class K:
    def m(self):
        return self.n()

    def n(self):
        return print("n")

    @property
    def v(self):
        return 1

    @v.setter
    def v(self, value):
        pass


if __name__ == "__main__":
    f(1)
''',
)

put("calls/pkg/__init__.py", "")
put("calls/pkg/a.py", "from .b import g\n\n\ndef f():\n    return g()\n")
put("calls/pkg/b.py", "def g():\n    return 1\n")
put("calls/one.py", "def shared():\n    return 1\n")
put("calls/two.py", "def shared():\n    return 2\n")
put(
    "calls/main.py",
    "import pkg.a\nfrom one import shared\n\n\ndef run(util):\n"
    "    pkg.a.f()\n    shared()\n    util()\n    getattr(pkg, 'x')()\n    print('done')\n\n\n"
    'if __name__ == "__main__":\n    run(print)\n',
)

put(
    "errors/syntax.py",
    "def ok():\n    return 1\n\n\ndef broken(:\n    pass\n\n\ndef ok2():\n    return 2\n",
)
put("errors/toplevel.py", "x = = 1\n\n\ndef fine():\n    return 1\n")
put("errors/stray.py", "x = 1\nbreak\n")
put("errors/empty.py", "")
put("errors/comments.py", "# only a comment\n")
put("errors/bad_utf8.py", b"def f():\n    return '\xff'\n")
put("errors/nul.py", b"def f():\n    return 1\x00\n")
put("errors/cookie.py", "# coding: nope\ndef f():\n    pass\n")
put(
    "encodings/latin1.py",
    "# -*- coding: latin-1 -*-\ndef f():\n    return 'caf\xe9'\n".encode("latin-1"),
)
put("encodings/bom.py", b"\xef\xbb\xbfdef f():\n    return 1\n")
put("encodings/crlf.py", b"def f(a):\r\n    if a:\r\n        return 1\r\n    return 2\r\n")

for rel in (
    ".hid/x.py",
    "__pycache__/x.py",
    ".h.py",
    "Up.PY",
    "sub/x.py",
    "skip/x.py",
    "tests/test_x.py",
    "gen_pb2.py",
):
    put(f"walk/{rel}", "def f():\n    return 1\n")
put("walk/notes.txt", "not python\n")
(root / "empty-dir").mkdir(parents=True, exist_ok=True)

put("case/cs.py", "def Foo():\n    pass\n\n\ndef foo():\n    pass\n")
put("collide/same/a/m.py", "def f():\n    pass\n")
put("collide/same/b/m.py", "def f():\n    pass\n")
put("collide/prefix/pkg.py", "def f():\n    pass\n")
put("collide/prefix/pkg/__init__.py", "def g():\n    pass\n")
put("collide/reserved/callgraph.py", "def f():\n    pass\n")
put("collide/upper/A.py", "def f():\n    pass\n")
if not (root / "collide/upper/a.py").exists():  # a case-insensitive file system says it does
    put("collide/upper/a.py", "def g():\n    pass\n")

nested = "".join(
    f"{'    ' * (n + 1)}try:\n{'    ' * (n + 2)}if a():\n{'    ' * (n + 3)}return 1\n"
    f"{'    ' * (n + 2)}f()\n{'    ' * (n + 1)}finally:\n"
    for n in range(12)
)
put("size/big.py", "def big():\n" + nested + "    " * 13 + "f()\n\n\ndef small():\n    return 1\n")
branches = "".join(f"    elif x == {i}:\n        y = g({i})\n" for i in range(1, 200))
put(
    "size/wide.py",
    "def wide(x):\n    if x == 0:\n        y = g(0)\n"
    + branches
    + "    return y\n\n\ndef g(v):\n    return v\n",
)

put("unicode/café.py", "def café():\n    return 1\n")
put("unicode/日本.py", "def f():\n    return 1\n")
put("unicode/my file & more.py", "def f():\n    return 1\n")
put("markup/markup.py", "def f():\n    x = '<b>bold</b>'\n    print('<i>hi</i>')\n    return x\n")

put("refresh/live.py", "def foo():\n    return 1\n\n\ndef bar():\n    return foo()\n")

put(
    "engines/hang.py",
    "import sys\nfor line in sys.stdin:\n    pass\n",
)
put(
    "engines/exit_early.py",
    "import sys\nsys.stderr.write('fake engine: giving up\\n')\nsys.stdin.readline()\nsys.exit(3)\n",
)
put(
    "engines/garbage.py",
    "import sys\nsys.stdin.readline()\nprint('hello', flush=True)\nsys.stdin.read()\n",
)
put(
    "engines/old_protocol.py",
    "import json, sys\nfor line in sys.stdin:\n    request = json.loads(line)\n"
    "    print(json.dumps({'protocol_version': 1, 'id': request.get('id'), 'ok': True, 'result': {}}), flush=True)\n",
)
put(
    "go_demo/cmd/app/main.go",
    'package main\n\nimport "github.com/example/app/internal/auth"\n\nfunc main() {\n\tauth.Login()\n}\n',
)
put(
    "go_demo/internal/auth/login.go",
    "package auth\n\nfunc Login() {\n\tsignToken()\n}\n",
)
put(
    "go_demo/internal/auth/token.go",
    "package auth\n\nfunc signToken() {}\n",
)
put(
    "go_demo/internal/auth/login_test.go",
    'package auth_test\n\nimport "github.com/example/app/internal/auth"\n\nfunc TestLogin() {\n\tauth.Login()\n}\n',
)
put(
    "go_demo/vendor/dep/dep.go",
    "package dep\n\nfunc Vendored() {}\n",
)
put(
    "go_demo/broken.go",
    "package main\n\nfunc ok() { work() }\n\nfunc bad() {\n\tx :=\n}\n",
)
print(f"Fixtures written to {root}")
```

</details>

| Directory | Used for |
|---|---|
| `demo/` | Every statement kind (`demo.py`), a cross-file call (`helper.py`), a property setter (`K.v` and `K.v@L68`), a module chart |
| `calls/` | Imports across files and packages, a name defined in two files (`shared`), unresolved calls (`util()` parameter, `getattr`, `print`) |
| `errors/` | Syntax errors in a function, at the top level and in module code; empty and comment-only files; undecodable files |
| `encodings/` | Latin-1 with a coding cookie, UTF-8 with BOM, CRLF line endings |
| `walk/` | Hidden files and directories, `__pycache__`, an upper-case `.PY`, a non-Python file, `--exclude` targets |
| `case/`, `collide/` | Output name clashes |
| `size/` | A function over the size limit (`big.py`) and a long but valid `if/elif` chain (`wide.py`) |
| `unicode/`, `markup/` | Non-ASCII and awkward file names; code that looks like HTML |
| `refresh/` | A file to edit while the desktop app is open |
| `engines/` | Fake engines that hang, exit, print garbage or speak an old protocol |
| `go_demo/` | Multi-file Go package (`internal/auth`), cross-package caller (`cmd/app`), external `*_test.go`, `vendor/`, and a broken function (`broken.go`) |

### 3.4 Shell helpers

```bash
export FLOWCHARTS=~/src/flowcharts            # your checkout
pfc() { uv run --project "$FLOWCHARTS" pyflowcharts "$@"; }
PY=$(uv run --project "$FLOWCHARTS" python -c 'import sys; print(sys.executable)')
APP="$FLOWCHARTS/build/desktop/flowcharts-desktop"   # or <package>/bin/flowcharts-desktop
cd manual-fixtures
# exit code of the last command: echo $?
```

```powershell
$env:FLOWCHARTS = 'C:\src\flowcharts'
$UV = (Get-Command uv).Source                # full path: keeps pfc working when PATH is cut down
function pfc { & $UV run --project $env:FLOWCHARTS pyflowcharts @args }
# Hide Graphviz for this session, wherever dot.exe comes from (installer, winget, Chocolatey shim):
function Hide-Dot {
    while ($dot = Get-Command dot -ErrorAction SilentlyContinue) {
        $dir = Split-Path $dot.Source
        $env:PATH = ($env:PATH -split ';' | Where-Object { $_ -and $_.TrimEnd('\') -ne $dir }) -join ';'
    }
}
$PY = uv run --project $env:FLOWCHARTS python -c "import sys; print(sys.executable)"
$APP = "$env:FLOWCHARTS\build\desktop\Release\flowcharts-desktop.exe"  # or <package>\flowcharts-desktop.exe
cd manual-fixtures
# exit code of the last command: $LASTEXITCODE  (cmd.exe: echo %ERRORLEVEL%)
```

Delete the output directories a test created before the next one (`rm -rf out out2 flowcharts`,
PowerShell `Remove-Item -Recurse out, out2, flowcharts`; add any other `-o` directory you used)
so that old files do not hide missing ones.

## 4. Automated suites as a first check

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| AUT-01 ★ | In the checkout: `uv run pytest -rs` | All tests pass. Tests that need Graphviz are listed as skipped only when `dot` is missing | | |
| AUT-02 | `uv run ruff check`, `uv run ruff format --check`, `uv run pyright` | No findings | | |
| AUT-03 | `ctest --test-dir build/desktop --output-on-failure` (Windows: add `-C Release`) | All 14 suites pass (`desktop-commandline` … `desktop-integration`) | | |
| AUT-04 | Windows only: AUT-01 on Python 3.12 and 3.14 (`uv run --python 3.12 pytest`) | All pass. CI never runs the full suite on Windows, so failures here are new information | – | |

## 5. Command line (`pyflowcharts`)

### 5.1 Basics

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| CLI-01 ★ | `pfc --version` | `pyflowcharts 0.1.0`, exit 0 | | |
| CLI-02 | `pfc --help` | Usage listing `PATH`, `-o/--output`, `-f/--format`, `--no-call-graph`, `--function`, `--variables`, `--no-parameters`, `--no-returns`, `--no-module`, `--exclude`, `--max-label`, `--version`, and the note to put input paths before options that take several values | | |
| CLI-03 ★ | `pfc demo` | Exit 0, nothing printed. `flowcharts/` holds `callgraph.svg`, `demo.json`, `demo.svg` (the module chart), `helper.json`, `demo/<function>.svg` and `helper/util.svg` | | |
| CLI-04 | `pfc` (no paths) | Usage text and `pyflowcharts: error: the following arguments are required: PATH`, exit 2 | | |
| CLI-05 | `pfc explore` | `explore: error: unsupported file type (no extension)`, exit 1: the old `explore` command is gone and the word is taken as a path (run it where nothing is named `explore`) | | |

### 5.2 Formats and output layout

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| CLI-10 ★ | `pfc demo -o out -f json dot mermaid svg png` | For each function of `demo.py` (`f`, `g`, `h`, `cleanup`, `fetch`, `session`, `K.m`, `K.n`, `K.v`, `K.v@L68`) a `.dot`, `.mmd`, `.svg` and `.png` in `out/demo/`; `out/demo.{dot,mmd,svg,png}` for the module chart; `out/demo.json`, `out/helper.json`; `out/callgraph.{dot,mmd,svg,png}` (no `callgraph.json`). Mermaid files end in `.mmd` | | |
| CLI-11 | Open `out/demo/f.svg` in a browser | Shapes: ovals for start/end, boxes for statements, diamonds for `if`/`match`, hexagons for loops, a parallelogram for `return`, an octagon for `raise`. Edge labels `True`/`False`, `next`/`done`, `case 1`, `case [x, y] if x`, `no match`; dashed `exception` edges from the `try` body to the `except` handler; a plain `finally` node on the normal path and a `finally (exception)` copy of the finally body. Hovering a node shows `line N` | | |
| CLI-12 | Open `out/demo/f.png`, `out/callgraph.svg` | Same chart as a picture; the call graph has one box per chart, clustered by file (`demo`, `helper`), edges `<module>→f`, `f→util`, `f→g`, `f→cleanup`, `fetch→session`, `K.m→K.n` | | |
| CLI-13 | Paste `out/demo/f.mmd` into <https://mermaid.live> | Renders; starts with `flowchart TD`; characters such as `>` appear correctly (they are written as `#62;`) | | |
| CLI-14 | Inspect `out/demo.json` | Keys `source`, `language`, `functions`, `module_name`, `module`, `schema_version` (3). Each call lists `candidates` and a `target`; `util()` in `f` targets `helper`'s `util` | | |
| CLI-15 | Run CLI-10 twice into `out` and `out2`; compare with `diff -r out out2`, or in PowerShell: `$h = { param($d) $r = (Resolve-Path $d).Path; Get-ChildItem -Recurse -File $d \| % { '{0} {1}' -f [IO.Path]::GetRelativePath($r, $_.FullName), (Get-FileHash $_).Hash } }; Compare-Object (& $h out) (& $h out2)` (no output means identical; PowerShell 7) | JSON, DOT and Mermaid are byte-identical between runs (PNG/SVG may differ only if Graphviz is not deterministic) | | |
| CLI-16 | Compare `out/demo/f.dot` and `f.mmd` from Linux and Windows (`sha256sum` / `Get-FileHash`) | Identical: text outputs use LF line endings on every platform | | |
| CLI-17 | `pfc demo -f png -f json` | Only JSON is written: `-f` is not cumulative, the last one wins (unlike `--function` and `--exclude`) | | |
| CLI-18 | `pfc demo -f gif` | `invalid choice: 'gif' (choose from 'json', 'dot', 'svg', 'png', 'mermaid')`, exit 2 | | |
| CLI-19 | `pfc demo/demo.py -o out/deeper/still` | Parent directories are created | | |

### 5.3 Chart options

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| CLI-30 | `pfc demo/demo.py -f svg` then the same with `--variables`; compare `demo/f.svg` and `demo/fetch.svg` | Without the flag, `n = 0` (in `f`) and `value = 1` (in `fetch`) have no node; with it they do. `n += i` and `n = -1` are drawn in both runs (a block that would otherwise be empty shows its assignments), and so is `m = util()` (it contains a call) | | |
| CLI-31 | `--no-parameters` | Start nodes read `def f(...)` and `async def fetch(...)` instead of the full signature (`def f(a, b: int = 2, *args, **kw) -> int`) | | |
| CLI-32 | `--no-returns` | Return nodes read `return` without the value | | |
| CLI-33 | `--no-module` | No `demo.svg` module chart; `<module>` is absent from the call graph | | |
| CLI-34 | `--no-call-graph` | No `callgraph.*`; JSON still lists calls | | |
| CLI-35 | `--max-label 10` | Long labels are cut to 10 characters ending in `…` | | |
| CLI-36 | `--max-label 0`, `--max-label abc` | `argument --max-label: must be a positive integer, got '0'` (resp. `'abc'`), exit 2 | | |

### 5.4 Selecting functions

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| CLI-40 | bash/PowerShell: `pfc demo/demo.py -f dot --function '<module>' K.v`; cmd.exe: `... --function "<module>" K.v` | Only `demo.dot`, `demo/K.v.dot` and `callgraph.dot` | | |
| CLI-41 | Same, but `<module>` unquoted | bash: a redirection error; PowerShell: a parse error (`<` is reserved); cmd.exe: an error from the redirection. **Record** the exact message per shell | | |
| CLI-42 | cmd.exe only: `--function '<module>'` (single quotes) | **Record.** Single quotes do not quote in cmd.exe, so `<` and `>` still redirect: expect a cmd error such as `The system cannot find the file specified.` (`--function "'<module>'"` instead gives `unknown function "'<module>'"`) | – | |
| CLI-43 | `pfc demo/demo.py --function nope` | `error: unknown function 'nope'; available: f, g, h, cleanup, fetch, session, K.m, K.n, K.v, K.v@L68, <module>`, exit 1, no output directory | | |
| CLI-44 | `pfc --function f demo` | The option takes `demo` as a function name: `the following arguments are required: PATH`, exit 2 | | |
| CLI-45 | `pfc errors/syntax.py --function ok broken` | `ok.svg` written, the warning for `broken` shown, exit 1; with `--function ok` alone exit 0 | | |

### 5.5 Inputs and directory walking

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| CLI-50 ★ | `pfc walk -f json -o out` | Only `out/Up.json`, `out/sub/x.json`, `out/skip/x.json`, `out/tests/test_x.json`, `out/gen_pb2.json`: hidden files and directories, `__pycache__` and `notes.txt` are skipped; `.PY` counts as Python | | |
| CLI-51 | `pfc walk -f json -o out --exclude skip 'tests/' '*_pb2.py'` (cmd.exe: no quotes needed, PowerShell: single quotes) | Only `Up.json` and `sub/x.json` | | |
| CLI-52 | `--exclude 'sub\x.py'` on Windows; `--exclude 'sub/x.py'` | Patterns use `/` on every platform: the backslash form matches nothing, the slash form excludes `sub/x.py` | | |
| CLI-53 | `pfc walk/.hid` (a hidden directory named directly) | It is walked: `x.json` is written | | |
| CLI-54 | `pfc walk/notes.txt`, `pfc nothere.py` | `walk/notes.txt: error: unsupported file type '.txt'`, `nothere.py: error: no such file`, exit 1 each | | |
| CLI-55 | `pfc demo/demo.py ./demo/demo.py demo` | Charted once, no collision | | |
| CLI-56 | `pfc empty-dir` | `warning: empty-dir: no source files found`, exit 0 | | |
| CLI-57 | `pfc errors/empty.py errors/comments.py -f json` | `warning: errors/empty.py: nothing to chart` and the same for `comments.py`, exit 0; empty JSON documents are written | | |
| CLI-58 | `pfc encodings -f json svg` | Exit 0: the Latin-1 cookie, the BOM and CRLF are honoured; `crlf.py` charts with correct line numbers | | |
| CLI-59 | `pfc unicode -f json svg` | Exit 0; `café.json`, `日本.json`, `my file & more.json` and their folders. On Windows check the console shows the names correctly (try `chcp 65001` if not) | | |
| CLI-60 | Linux: symlink a directory into the walk (`ln -s ../demo walk/link`), run CLI-50, then `rm walk/link` | The linked directory is skipped | | – |
| CLI-61 | Windows, in PowerShell in the fixtures directory (`mklink` is a cmd.exe command, so call it through `cmd /c`; a junction target is relative to the current directory): `cmd /c mklink /J walk\junction demo`, run CLI-50; then `cmd /c mklink /J walk\loop walk` and run it again. Clean up with `cmd /c rmdir walk\junction walk\loop` | **Record**: is the junction skipped like a symlink, walked (duplicate `demo` charts under `junction/`), or does the loop junction recurse? See [Q-5](#8-open-questions-to-confirm) | – | |
| CLI-62 | Linux: `chmod 000 walk/sub`, run CLI-50, then `chmod 755 walk/sub` | `walk/sub: error: cannot read directory: Permission denied`, the rest is charted, exit 1 (not as root) | | – |
| CLI-63 | Windows: deny read on a file (cmd.exe: `icacls walk\Up.PY /deny "%USERNAME%:R"`; PowerShell: `icacls walk\Up.PY /deny "${env:USERNAME}:R"`), run CLI-50, then remove the rule (`icacls walk\Up.PY /remove:d %USERNAME%` / `… /remove:d $env:USERNAME`) | `…Up.PY: error: <OS message>`, other files charted, exit 1. **Record** the message | – | |
| CLI-64 | `pfc go_demo -f json dot --exclude '*_test.go' -o out` | Exit 1 because `broken.go`'s `bad` is skipped with a warning; `ok`, `main`, `Login`, and `signToken` are charted; `vendor/` and `login_test.go` are skipped; `callgraph.dot` links `main → Login` and `Login → signToken` | | |
| CLI-65 | Put `foo.py` and `foo.go` in a temp folder and run `pfc <dir> -f json -o out` | `error: output name collision: … both map to 'foo'; run them separately with different --output directories`, exit 1, nothing written | | |

### 5.6 Errors and warnings in source files

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| CLI-70 ★ | `pfc errors -f json -o out` | Exit 1 and exactly these lines (sorted by file): `errors/bad_utf8.py: error: cannot decode source: 'utf-8' codec can't decode byte 0xff in position 21: invalid start byte`, `errors/cookie.py: error: cannot decode source: unknown encoding: nope`, `errors/nul.py: error: source code cannot contain null bytes`, `errors/stray.py:2: warning: syntax error in module code; module chart skipped`, `errors/syntax.py:5: warning: syntax error in 'broken'; function skipped`, `errors/toplevel.py:1: warning: syntax error outside functions; nearby code may be missing`. Windows shows `errors\…` paths | | |
| CLI-71 | Check `out/syntax.json` and `out/toplevel.json` | `ok` and `ok2` are charted; `fine` is charted; `toplevel.json` has no module chart | | |
| CLI-72 | `pfc size -f json` | `size/big.py:1: warning: 'big' is too large to chart (more than 10000 nodes); function skipped`, `small` and `wide` are charted, exit 1 | | |
| CLI-73 | Edit `size/wide.py` into a chain of about 400 `elif` branches (change `range(1, 200)` to `range(1, 400)` in the fixture script) | **Record.** On Linux this gives `error: code is too deeply nested to chart` for the whole file; see [Q-6](#8-open-questions-to-confirm) | | |

### 5.7 Output names and output safety

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| CLI-80 | `pfc case/cs.py -f dot -o out` | `warning: case/cs.py: functions 'Foo' and 'foo' differ only in case; their files overwrite each other on case-insensitive file systems`, exit 0. Linux: both `Foo.dot` and `foo.dot` exist. Windows: only one file remains | | |
| CLI-81 | `pfc collide/same/a/m.py collide/same/b/m.py` | `error: output name collision: … both map to 'm'; run them separately with different --output directories`, exit 1, nothing written | | |
| CLI-82 | `pfc collide/prefix` | `error: output name collision: collide/prefix/pkg.py maps to 'pkg' and collide/prefix/pkg/__init__.py to 'pkg/__init__', which would share the directory 'pkg'; …`, exit 1 | | |
| CLI-83 | `pfc collide/reserved`; then with `--no-call-graph` | `error: output name collision: collide/reserved/callgraph.py maps to 'callgraph'; it is reserved for the call graph; rename the file, chart its parent directory instead, or pass --no-call-graph`, exit 1; with the flag exit 0 | | |
| CLI-84 | Linux: `pfc collide/upper -f json` | `… A.py and … a.py map to 'A' and 'a', which differ only in case; …`, exit 1 (Windows cannot hold both files, so the fixture has only `A.py` there) | | – |
| CLI-85 | Linux: `mkdir real && ln -s real lnk && pfc demo -o lnk`. Windows (PowerShell): `mkdir real; cmd /c mklink /J lnk real; pfc demo -o lnk`; with Developer Mode also `cmd /c mklink /D lnk2 real` | `error: refusing to write through symbolic link lnk`, exit 1, nothing in `real`. `-o real` works. Clean up afterwards (`rm lnk` / `cmd /c rmdir lnk lnk2`) | | |
| CLI-86 | Create `out/demo` as a link to another directory, then `pfc demo -o out` | That subtree is refused with the same error; the rest of `out` is written; exit 1 | | |
| CLI-87 | Create a regular file `afile`, then `pfc demo -o afile` | `error: cannot write afile: <OS message>`, exit 1. **Record** the Windows message | | |
| CLI-88 | Linux: `pfc demo -o out`, `ln out/demo.json hard.json`, `echo marker >> hard.json`, `pfc demo -o out` again, then `stat -c %h out/demo.json hard.json` and `tail -n1 hard.json` | `out/demo.json` was replaced (no `marker`, link count 1); `hard.json` still ends with `marker` (link count 1) | | – |
| CLI-89 | Windows: make an output file read-only (`attrib +r out\demo.json`) and run again | **Record**: replaced, or `error: cannot write …`? No `.tmp` files may remain in `out` | – | |
| CLI-90 | Windows: `pfc demo -o` with a path longer than 260 characters, with and without *LongPathsEnabled* | **Record** whether it writes or reports `error: cannot write …` | – | |

### 5.8 Graphviz

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| CLI-100 ★ | Hide Graphviz. Linux: `mkdir -p /tmp/nodot && ln -sf "$(command -v uv)" /tmp/nodot/uv && PATH=/tmp/nodot pfc demo -o out`. PowerShell (helpers from 3.4): `Hide-Dot; pfc demo -o out` | `error: Graphviz 'dot' executable not found; install Graphviz (e.g. 'sudo apt install graphviz') or use --format json dot mermaid` (Windows: `install Graphviz (from https://graphviz.org/download/, with its bin folder on PATH)`), printed once, exit 2. JSON files are written, SVGs are not. PowerShell: `Hide-Dot` removes every `PATH` directory that provides `dot.exe` (including a Chocolatey shim directory); open a new terminal afterwards, as the change lasts for the session | | |
| CLI-101 | Same, with `-f json dot mermaid` | Exit 0, no message | | |
| CLI-102 | Same as CLI-100, plus `errors/syntax.py` | Exit 1: errors outrank the missing-Graphviz code 2 | | |
| CLI-103 | Linux: put a fake `dot` first on `PATH`: `mkdir -p /tmp/fakedot && printf '#!/bin/sh\necho boom >&2\nexit 3\n' > /tmp/fakedot/dot && chmod +x /tmp/fakedot/dot && PATH=/tmp/fakedot:$PATH pfc demo -o out` | `error: cannot render out/…svg: boom` for each picture, text formats still written, exit 1 | | – |

## 6. Desktop app

Start the app with `"$APP" <paths>` (PowerShell: `& $APP <paths>`). With the development build
the engine runs through `uv` from your checkout; with a package it is the bundled
`engine/flowcharts-engine`. Most tests apply to both; section 7 repeats the essentials for the
packages. Tree rows are written as `file.py › chart`: the tree shows file names with their
extension, inside folder rows, and the chart names below them.

### 6.1 Launching and the command line

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-01 ★ | `"$APP" demo` | A window titled `Flowcharts`, about 1500×900. The bottom-right status reads `Starting engine…` (possibly `Working…`), then `Ready`; the graph area shows `Analysing source files…`, then the run's call graph, with `Call graph` selected in the tree | | |
| APP-02 | `"$APP"` with no paths | Graph area: `Open Python files or a folder to get started`; status becomes `Ready`; Back and Forward are disabled | | |
| APP-03 | `"$APP" --help`, `"$APP" --version` | Linux: help text (`Native flowchart explorer (Qt Widgets)`, options `--engine`, `--engine-argument`, `--variables`, `--no-parameters`, `--no-returns`, `--no-module`, `--max-label <N>`, `--exclude <GLOB>`, argument `paths`) and `flowcharts-desktop 0.1.0`, exit 0, no window. Windows: **record** whether the text appears in the console, in a message box, or not at all; also try `& $APP --version 2>&1 \| Out-String` ([Q-8](#8-open-questions-to-confirm)) | | |
| APP-04 | `"$APP" --max-label 0 demo`, `--max-label abc`, `--exclude / demo` | No window, exit 1, `flowcharts-desktop: error: --max-label: must be a positive integer, got '0'` (resp. `--exclude: must name a file or directory, got '/'`) on stderr. Windows: the GUI program does not block the shell; use `& $APP --max-label 0 demo 2>&1 \| Out-String; $LASTEXITCODE` (the pipe makes PowerShell wait) or `(Start-Process -Wait -PassThru $APP -ArgumentList '--max-label','0').ExitCode`. Without redirection a message box may appear instead; **record** which | | |
| APP-05 | Windows: a shortcut to the exe with target arguments `--max-label 0`, started by double-click | A **Critical** message box titled `flowcharts-desktop` with the same text, shown as plain text; no main window after OK | – | |
| APP-06 | `"$APP" --bogus` | `flowcharts-desktop: Unknown option 'bogus'.`, exit 1 (Windows: as in APP-04, record where it appears) | | |
| APP-07 | `"$APP" --variables --no-parameters --no-returns --no-module --max-label 25 demo` | View → Chart options: *Show variables* ticked, *Show parameters*, *Show returns* and *Module chart* unticked, item `Max label length (25)…`; charts drawn accordingly | | |
| APP-08 | `"$APP" --exclude 'tests/' --exclude '*_pb2.py' walk` | The tree has the folders `skip` and `sub` (each with `x.py`) and the file `Up.PY`, but no `tests` folder and no `gen_pb2.py` | | |
| APP-09 | `"$APP" --exclude 'tests/' '*_pb2.py' walk` | The desktop option takes **one** value: `*_pb2.py` is opened as a path and reported as `…: error: no such file` in Diagnostics (unlike the CLI) | | |
| APP-10 | From another directory: `cd /tmp` (`cd $env:TEMP`) and start the app with a relative path to the fixtures | Relative paths resolve against the directory you started from | | |
| APP-11 | Development build only: create `pyflowcharts.py` containing `raise SystemExit(7)` in an empty directory, `cd` there and start the app | The app works normally: nothing in the launch directory is imported. Windows: also put a dummy `uv.exe` there; it must not run | | |

### 6.2 Window, menus, toolbar and shortcuts

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-20 ★ | Look at the window after APP-01 | Left: **Workspace** (search box and tree) above **Calls**; right: **Source**; bottom: **Diagnostics** (hidden unless there are problems); centre: the chart. Toolbar *Navigation*: `Open files`, `Back`, `Forward`, `Call graph`, `Fit graph` | | |
| APP-21 | Open the **File** menu | `Open files…` (Ctrl+O), `Open folder…`, `Reload`, `Restart analysis engine`, separator, `Quit`. **Record** the Reload shortcut: the app binds only the platform's first standard key, so it is F5 on Windows and F5 **or** Ctrl+R on Linux depending on the desktop theme, and only the key shown works. Linux: Quit shows Ctrl+Q; Windows: **record** (expect none; Alt+F4 closes) | | |
| APP-22 | Open the **View** menu | `Fit graph` (Ctrl+0), `Zoom in`, `Zoom out`, separator, `Source`, `Diagnostics`, `Search charts` (Ctrl+F), separator, `Chart options ▸`, `Workspace`, `Calls`. **Record** the shortcuts shown for Zoom in/out | | |
| APP-23 | Alt+F, Alt+V; underlined letters | Menus open from the keyboard; mnemonics work (`&Fit graph`, `Zoom &in`, `&Search charts`, `&Chart options`, …) | | |
| APP-24 | File → Open files…; choose `demo/demo.py` and `calls/main.py` together; then Cancel the dialog once | Dialog `Open source files` with filters `Source files (*.py)` and `All files (*)`; several files can be chosen; they replace the workspace. Cancel changes nothing | | |
| APP-25 | File → Open files…, filter *All files*, choose `walk/notes.txt` | Diagnostics: `…notes.txt: error: unsupported file type '.txt'`; the tree shows the file with a warning icon | | |
| APP-26 | File → Open folder… → `calls` | Dialog `Open source folder`; the folder is walked like the CLI does | | |
| APP-27 | Close the docks with their × buttons; bring them back from View; drag a dock to float it, to another side, and onto another dock to tab them | All work; the chart stays usable. The layout is **not** remembered after a restart (documented) | | |
| APP-28 | File → Quit (Linux Ctrl+Q; Windows menu or Alt+F4), then check processes (`pgrep -af pyflowcharts.desktop; pgrep -af flowcharts-engine`, Task Manager) | The window closes and no engine, `uv` or `python` process is left behind | | |

### 6.3 Workspace tree and search

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-30 ★ | `"$APP" calls` | First row `Call graph`; then the folder `pkg` (with `__init__.py` greyed out because it is empty, `a.py › f`, `b.py › g`), then the files `main.py`, `one.py`, `two.py`. Folders come before files and everything starts expanded. `main.py` lists `run` then `<module>` (module chart last); functions are in line order | | |
| APP-31 | Hover a file row and a folder row | A file row shows the full source path (Windows: backslashes; an unreadable file adds its error on a second line); a folder row shows its path relative to the opened folder (`pkg`) | | |
| APP-32 | Click a function row, the `Call graph` row, a file row, a folder row | A single click (or arrow keys) opens: the chart; the call graph; the file view (source shown, graph area `Choose a function or the module chart`); folders do nothing | | |
| APP-33 | `"$APP" errors` | `syntax.py` lists `ok`, `broken (skipped)` with a warning icon (tooltip: the skip message), `ok2`; selecting `broken` shows `syntax error in 'broken'; function skipped` and highlights line 5. `stray.py` has one child, `<module> (skipped)`, which shows `syntax error in module code; module chart skipped` and highlights line 2. `toplevel.py` lists `fine`. `bad_utf8.py`, `cookie.py` and `nul.py` have warning icons and show their error. Only `empty.py` and `comments.py` are greyed out | | |
| APP-34 | Collapse `pkg` and `main` (APP-30), then edit and save `calls/main.py` (add a blank line) | After the refresh `pkg` and `main` are still collapsed; the others stay expanded | | |
| APP-35 ★ | Press `/`, type `shar` | Focus jumps to the search box (`Search functions or files…`); only `one.py › shared` and `two.py › shared` remain, expanded; the first `shared` is highlighted but not opened | | |
| APP-36 | In the search: Down, Up, Enter; search again and press Esc twice | Down/Up move between matching **charts** only (stop at the ends); Enter opens the highlighted chart and clears the search; the first Esc clears the text, the second does nothing to the search. Afterwards the tree has its earlier expansion | | |
| APP-37 | Search `call graph`; search `pkg/`; type only spaces | `Call graph` row matches; folder path matching works; whitespace alone is not a search | | |
| APP-38 | Nordic layout: Shift+7 (types `/`); Ctrl+F | Both focus the search. Inside the search box, typing `/` adds the character | | |
| APP-39 | Windows: with text in the search box press Backspace | Deletes a character and does not navigate (the app binds only Alt+Left to Back; this checks that nothing else takes Backspace) | – | |

### 6.4 Chart view

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-40 ★ | Open `demo.py › f` | The flowchart appears fitted to the window; a chart that would need more than ×1.5 enlargement is shown at 100 %. Shapes and labels match CLI-11 | | |
| APP-41 | Mouse wheel, Ctrl++ / Ctrl+-, Ctrl+0, toolbar `Fit graph`; drag on empty canvas | Wheel zooms around the pointer; menu zoom steps ×1.25 / ×0.8; zoom stops between 2 % and 3000 %; Ctrl+0 fits; dragging the background pans with a hand cursor. **Record** touchpad pinch/two-finger scroll | | |
| APP-42 | Hover nodes, edges, clusters | Pointing hand only over nodes; tooltip `line N` or `lines A–B`, plus `Double-click to open <name>` on a node with exactly one linked call | | |
| APP-43 | Click a node; click the background | The node is outlined and filled; Source highlights its lines and scrolls to them; status bar `<first line of the label> · line N` (or `· lines A–B`, plus ` · Double-click to open` where it applies); Calls gains `This node calls (N)`. Clicking the background clears all of this | | |
| APP-44 | Labels of nodes with calls in `demo.py › f` | `m = util()`, `x = g(a)` and `cleanup()` are underlined (linked calls); `for i in range(a)` (only an unresolved call) is not | | |
| APP-45 ★ | Double-click `m = util()` | `helper.py › util` opens and is added to the history. Double-clicking a node with no linked call, or with several targets, does nothing | | |
| APP-46 | `"$APP" markup`, open `f`, select nodes | Labels, tooltips and the status bar show `<b>bold</b>` and `<i>hi</i>` literally (no bold or italics) | | |
| APP-47 | Focus the canvas, press arrows and PageUp/PageDown | They scroll the view; there is no keyboard selection of nodes (known limitation; record) | | |
| APP-48 | Open `size`, then `wide.py › wide` | A tall chart; pan, zoom and fit stay responsive. **Record** how long the layout takes (`Laying out graph…`) | | |

### 6.5 Source pane

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-50 ★ | With `demo.py › f` open, click line 12 (`elif i < 0:`) in Source | The smallest node for that line is selected and scrolled into view | | |
| APP-51 | Drag to select text in Source | Text selection works and does not change the chart selection | | |
| APP-52 | With `f` open, click a line inside `g` (line 30), then the top-level line 72 (`if __name__ …`) | `g` opens with the node for that line selected (history entry added); then `<module>` opens. Any line outside the functions, blank lines included, opens `<module>` because `demo.py` has a module chart | | |
| APP-52b | Open `calls`, then `pkg › a.py › f` and click line 1 (`from .b import g`) | `a.py` has no module chart: the selection clears and `f` stays open | | |
| APP-53 | Open `encodings`, then `crlf.py › f` and `latin1.py › f` | Line numbers match the file; `café` shows correctly in the Latin-1 file; clicks map to the right nodes | | |
| APP-54 | Open the call graph, click in Source | Source is empty; clicks do nothing | | |

### 6.6 Calls pane and call graph

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-60 ★ | `"$APP" calls`, open `pkg › a.py › f` | Calls shows `Called by (1)` with `run` and `Calls (1)` with `g`; empty groups show a greyed `None` | | |
| APP-61 | Open `main.py › run` | `Called by (1)`: `<module>`; `Calls (2)`: `shared (one)`, then `f` (only names defined in several files carry the file in brackets). Enter or double-click on an entry opens it; single-click does not navigate | | |
| APP-62 | In `run`, select the node `util()`, then `getattr(pkg, 'x')()`, then `shared()` | `This node calls (1)` with a greyed `util`; `This node calls (2)` with greyed `getattr(pkg, 'x')` and `getattr`; `This node calls (1)` with `→ one.shared`, which opens on Enter/double-click. Greyed entries cannot be activated | | |
| APP-63 | Click `Call graph` (toolbar or tree) | One cluster per file, nodes for each function and `<module>`; title `Call graph — Flowcharts`; Calls shows `Open a function chart to see what calls it and what it calls.` | | |
| APP-64 | Click and double-click nodes in the call graph | Status bar `<module>.<name> · Double-click to open` (`main (module)` for a module chart); double-click opens the chart | | |
| APP-65 | `"$APP" empty-dir`, open the call graph | `No charts in this workspace`; Diagnostics shows `warning: …empty-dir: no source files found` | | |
| APP-66 | File → Open files… filter; then open `go_demo` with `--exclude '*_test.go'` | The file dialog offers `Source files (*.py *.go)`, `Python (*.py)`, and `Go (*.go)`. `go_demo` shows `cmd/app/main.go` and `internal/auth/{login,token}.go`, skips `vendor/` and `login_test.go`, and Diagnostics reports `broken.go`'s skipped `bad` function | | |
| APP-67 | In `go_demo`, open `token.go › signToken`, double-click `Login` in Calls, then edit and save `login.go` | Calls shows `Called by (1): Login`; activating `Login` opens `login.go › Login` with `Calls (1): signToken`; saving an edit refreshes the chart within 1–2 s | | |

### 6.7 History and window title

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-70 ★ | Visit `f`, then `g`, then the call graph, then press Back twice and Forward once (toolbar or Alt+Left / Alt+Right) | Back/Forward walk through the visited views and are disabled at the ends | | |
| APP-71 | Go Back, then open a different chart | The forward entries are dropped | | |
| APP-72 | Window titles | No chart: `Flowcharts`; chart: `<qualname> — <absolute path> — Flowcharts` (module chart: `<module> — …`); call graph: `Call graph — Flowcharts`; file view or skipped function: `<path> — Flowcharts` | | |
| APP-73 | File → Reload (the shortcut recorded in APP-21) with a chart open | The same paths are opened afresh and the run's **call graph** is shown, not the chart that was open; history holds only that view; Diagnostics is cleared and refilled | | |

### 6.8 Chart options in the app

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-80 ★ | View → Chart options → Show variables (with `demo.py › f` open) | Re-analyses at once; plain assignments appear; the same chart stays open with its zoom and pan | | |
| APP-81 | Toggle Show parameters, Show returns | Start and return node labels change as in CLI-31 / CLI-32 | | |
| APP-82 | Open `demo.py › <module>`, untick Module chart, tick it again | `<module>` rows disappear and the open view shows `This chart no longer exists. Choose another chart in the list, or open the call graph.`; ticking it again brings the chart back | | |
| APP-83 | Max label length (60)… → enter 12; open the dialog again and Cancel | Dialog `Max label length`, `Truncate node labels to this many characters:`, minimum 1; labels cut at 12 with `…`; the menu reads `Max label length (12)…`; Cancel changes nothing | | |
| APP-84 | Options after Reload and after File → Restart analysis engine | They are kept (including `--exclude` from the command line) | | |

### 6.9 Live refresh

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-90 ★ | `"$APP" refresh`, open `bar`, zoom and select a node. Change `return foo()` to `return foo() + 1` and save | Within about 1–2 seconds the chart updates; zoom, pan and the selection are kept; no flicker when nothing changed | | |
| APP-91 | Rename `foo` to `baz` and save while `foo` is open; then rename it back | The notice `This chart no longer exists…` appears; Back/Forward still work; after renaming back the chart returns with its earlier view | | |
| APP-92 | Break `foo` (`def foo(:`) and save; fix it | The tree shows `foo (skipped)`, the graph area the skip message, Diagnostics opens; after the fix the chart is drawn again and Diagnostics hides itself | | |
| APP-93 | Add `refresh/new.py`, delete it, rename `live.py` while it is open | The tree follows; a removed open file shows `Source file is no longer in the workspace` or the notice | | |
| APP-94 | Edit with several editors: VS Code, vim/nano (Linux), Notepad and Notepad++ (Windows), JetBrains with "safe write" on | Every save is picked up. **Record** editors that need a second save or F5 | | |
| APP-95 | Write continuously: `while true; do echo '# x' >> refresh/live.py; sleep 0.1; done` / `while ($true) { Add-Content refresh\live.py '# x'; Start-Sleep -Milliseconds 100 }` for 15 s | The app keeps updating roughly every 3 seconds (1 s poll plus at most 2 s waiting for writes to settle) and stays responsive; `Working…` shows during each wait and `Ready` after each update. **Record** anything that freezes the window | | |
| APP-96 | Linux: `chmod 000 refresh/live.py`, wait, `chmod 644 refresh/live.py` | `…live.py: error: Permission denied` in the tree and Diagnostics; after restoring, the chart returns **without** editing the file | | – |
| APP-97 | Windows: lock the file in PowerShell: `$f = [IO.File]::Open("$PWD\refresh\live.py", 'Open', 'Read', 'None')`, wait, then `$f.Close()` | **Record** the error shown while locked; after `Close()` the chart returns without editing the file | – | |
| APP-98 | Same-size edit with a restored timestamp. First save the time (Linux: `cp -p refresh/live.py /tmp/live.bak`; PowerShell: `$before = (Get-Item refresh\live.py).LastWriteTime`), change `return 1` to `return 2` in `foo` (same size), then restore the time (`touch -r /tmp/live.bak refresh/live.py`; `(Get-Item refresh\live.py).LastWriteTime = $before`) | Linux: detected (the inode change time differs). Windows: **record**, with the Python version; see [Q-4](#8-open-questions-to-confirm) | | |
| APP-99 | Open a folder on a network share or a OneDrive folder (Windows) / an NFS or SMB mount (Linux), edit a file there | **Record** whether refresh works and how long it takes | | |

### 6.10 Diagnostics and awkward input

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-100 ★ | `"$APP" errors` | Diagnostics opens by itself with six lines, all with absolute paths: the three `<path>: error: …` file errors, `<path>/toplevel.py:1: warning: syntax error outside functions; nearby code may be missing`, then `<path>/stray.py:2: <module>: syntax error in module code; module chart skipped` and `<path>/syntax.py:5: broken: syntax error in 'broken'; function skipped` | | |
| APP-101 | `"$APP" errors/empty.py` | `warning: …empty.py: nothing to chart` | | |
| APP-102 | `"$APP" unicode` | All three files appear with correct names; charts and refresh work. Windows: also a folder with spaces and non-ASCII characters in its path | | |
| APP-103 | Linux: create a file with an undecodable name: `printf 'def f():\n    return 1\n' > "$(printf 'odd\xff.py')"` in a new folder, open the folder | The app lists the file and its chart without disconnecting the engine. **Record** how the name is shown | | – |
| APP-104 | `"$APP" collide/same/a/m.py collide/same/b/m.py` | Diagnostics shows the output-name collision; **record** what the tree shows | | |
| APP-105 | Very large input: open the Python standard library (Linux `/usr/lib/python3.*`, Windows `<python>\Lib`), open the call graph | The UI stays responsive while analysing (`Working…`). If the layout takes over 30 s: `rendering took longer than 30 s` in the graph area and Diagnostics, and the engine stays connected | | |

### 6.11 Engine failures

Fake engines are in `fixtures/engines/`. Start them with
`"$APP" --engine "$PY" --engine-argument="$PWD/engines/<name>.py" demo`
(PowerShell: `& $APP --engine $PY --engine-argument="$PWD\engines\<name>.py" demo`).

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-110 | Engine missing: start the development build with `uv` not on `PATH` (Linux: `PATH=/nonexistent "$APP" demo`; Windows: remove the uv directory from `$env:PATH` in a new terminal) | Status `Engine disconnected`; Diagnostics and the status bar: `Could not find the analysis engine. Install uv and put it on PATH, or choose an engine with --engine.` | | |
| APP-111 | `--engine /nonexistent/engine` | `Could not start the analysis engine: <reason>` and `Check the engine executable and its dependencies.`; **record** the reason text per OS | | |
| APP-112 | `exit_early.py` | `The analysis engine exited (code 3).` followed by `fake engine: giving up`; status `Engine disconnected`. The graph area stays at `Analysing source files…` (seen on Linux; [Q-3](#8-open-questions-to-confirm)) | | |
| APP-113 | `garbage.py` | `Invalid JSON response from engine: …`; engine disconnected | | |
| APP-114 | `old_protocol.py` | `Incompatible engine protocol; this GUI requires protocol version 2` | | |
| APP-115 | `hang.py` | **Record.** The status goes to `Working…` and the graph area stays at `Analysing source files…`; nothing times out, by design (`docs/desktop-protocol.md`: `open` and `refresh` have no client deadline). File → Restart analysis engine and Quit must still work | | |
| APP-116 | With the real engine running, kill it (Linux `pkill -f pyflowcharts.desktop`, package `pkill -f flowcharts-engine`; Windows: Task Manager → end `python.exe` or `flowcharts-engine.exe`) | Within a second: `Engine disconnected`; Diagnostics `The analysis engine exited (code N).` or `The analysis engine crashed.` with its last error output. Charts already drawn stay visible | | |
| APP-117 | After APP-116: File → Restart analysis engine | The workspace is cleared, the engine starts again, the same paths are reopened (showing the call graph, as after Reload) and the status returns to `Ready` | | |
| APP-118 | Click quickly through many charts in the tree | Only the last one is drawn; no stale charts flash, no errors | | |

### 6.12 Graphviz in the app

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-120 ★ | Start the app without Graphviz on `PATH` (as in CLI-100; PowerShell: `Hide-Dot; & $APP demo`; Linux with the package: `PATH=/nonexistent <package>/bin/flowcharts-desktop demo`) and open a chart | Tree and Source work; the graph area and Diagnostics show `Graphviz 'dot' could not be found. Install Graphviz and make sure dot is on PATH.`; status stays `Ready` (not disconnected); selecting another chart shows it again | | |
| APP-121 | Install Graphviz (or restore `PATH`) and restart the app | Charts draw. A `PATH` change does not reach an app that is already running | | |
| APP-122 | Linux: fake `dot` scripts first on `PATH`: (a) `echo boom >&2; exit 3`, (b) `sleep 100`, (c) `cat >/dev/null; echo notjson` | (a) `boom`; (b) after 30 s `rendering took longer than 30 s`; (c) `Graphviz returned invalid JSON layout data`. The engine stays connected and selecting the chart again retries | | – |
| APP-123 | Compare `demo.py › f` drawn on Linux and on Windows | Same structure; fonts may differ. **Record** clipped or overlapping text, and any `Unsupported Graphviz …` message (there should be none) | | |

### 6.13 Display and desktop integration

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| APP-130 | Display scaling 100 %, 150 %/125 %, 200 % (Windows Settings → Display; GNOME/KDE scaling; Linux also `QT_SCALE_FACTOR=1.5`) | Text and lines stay sharp and proportional; docks, menus and dialogs are not clipped; fit and zoom still work | | |
| APP-131 | Move the window between monitors with different scaling | It re-scales without artefacts | | |
| APP-132 | Dark mode / dark theme; Windows high-contrast theme | Menus, tree, Source (gutter and highlight) and Diagnostics stay readable. **Record** how charts look (their colours come from Graphviz) | | |
| APP-133 | Linux: Wayland session (runs through XWayland), then an X11 session | Both work: window decorations, focus, clipboard (copy from Source), file dialogs. `QT_QPA_PLATFORM=wayland` with a **package** fails, because only the X11 plugin is shipped (expected) | | – |
| APP-134 | Use the app with the keyboard only: Tab between docks, menus with Alt, tree with arrows | **Record** what cannot be reached without a mouse (known: no keyboard node selection) | | |
| APP-135 | Screen reader (Orca on Linux, Narrator on Windows), optional | **Record** whether the tree, menus and `Interactive flowchart` are announced | | |

## 7. Release packages

Use a downloaded CI artifact or a package you built. Test on a machine (or VM/container)
**without** Python, uv, Qt or a compiler where possible; Graphviz is the only requirement.

### 7.1 Contents

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| PKG-01 ★ | Unpack (`tar -xzf flowcharts-desktop-*-linux-x86_64.tar.gz` / Explorer → Extract all or `Expand-Archive`) into an empty folder | One top folder `flowcharts-desktop-0.1.0-linux-x86_64` / `…-windows-x64` | | |
| PKG-02 | Linux layout: `find . -path ./bin/engine/_internal -prune -o -print \| sort` | `bin/flowcharts-desktop`, `bin/qt.conf`, `bin/engine/flowcharts-engine`, `bin/engine/THIRD-PARTY-NOTICES.txt`, `lib/libQt6*.so.6*`, `lib/libicu*.so.73*` (`lib64/` in a package built on Fedora), `plugins/platforms/libqxcb.so` and other plugin folders, `LICENSE`, `README.txt`, `THIRD-PARTY-NOTICES.txt`, `licenses/` (GPL-3.0-only, LGPL-3.0-only, ICU-73.2-LICENSE) | | – |
| PKG-03 | Linux: `readelf -d bin/flowcharts-desktop \| grep -i runpath`; `ldd bin/flowcharts-desktop \| grep Qt` | RUNPATH `$ORIGIN/../lib*`; Qt resolves into the package's `lib/`, not the system | | – |
| PKG-04 | Windows layout: `Get-ChildItem -Recurse -Name \| ? { $_ -notlike 'engine\_internal*' }` | `flowcharts-desktop.exe`, `Qt6Core.dll`, `Qt6Gui.dll`, `Qt6Widgets.dll`, `Qt6Network.dll`, `qt.conf`, `msvcp140*.dll`, `vcruntime140*.dll`, `concrt140.dll`, `plugins\…` (platforms, styles, imageformats, generic, tls, networkinformation), `engine\flowcharts-engine.exe`, `engine\THIRD-PARTY-NOTICES.txt`, `LICENSE`, `README.txt`, `THIRD-PARTY-NOTICES.txt`, `licenses\`. **No** `bin\`, `opengl32sw.dll`, `D3Dcompiler_47.dll`, `dxcompiler.dll`, `dxil.dll`, or debug DLLs (`Qt6*d.dll`) | – | |
| PKG-05 | Read `README.txt`, `THIRD-PARTY-NOTICES.txt`, `LICENSE`, `engine/THIRD-PARTY-NOTICES.txt` | Statements are accurate for this platform: MIT licence; Qt under LGPL-3.0 with the licence texts; ICU 73.2 (Linux only, matching `lib/libicu*.so.73.2`); MSVC runtime (Windows only); the engine's notices list Python, zlib, bzip2, xz, libffi (and zstd only if frozen with Python ≥ 3.14), tree-sitter, tree-sitter-python, graphviz and PyInstaller; Graphviz is said **not** to be included. Every shipped library is covered by a notice | | |

### 7.2 Running on a clean machine

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| PKG-10 ★ | Start the app with a file: `bin/flowcharts-desktop ~/manual-fixtures/demo` / double-click `flowcharts-desktop.exe`, then File → Open folder… | The window opens, the bundled engine is used (no uv or Python needed), charts draw | | |
| PKG-11 | `--version`, `--help` from the package | `flowcharts-desktop 0.1.0` (Windows: as recorded in APP-03) | | |
| PKG-12 | Check processes while running and after quitting | The child is `flowcharts-engine` (Linux: `ps -ef \| grep flowcharts-engine`; Windows: Task Manager). No process remains after Quit. On Windows, **record** whether a console window flashes when the engine starts | | |
| PKG-13 | Smoke script from a checkout: `uv run --no-sync python desktop/packaging/smoke_test.py <exe> <any .py>` (Linux without a desktop: prefix `xvfb-run -a`) | `… kept running for 8 s`, exit 0 | | |
| PKG-14 | Start with only system directories on `PATH` plus Graphviz. Linux: `env -i HOME=$HOME DISPLAY=$DISPLAY XAUTHORITY=$XAUTHORITY XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR PATH=/usr/bin:/bin bin/flowcharts-desktop demo`. PowerShell: `$env:PATH = "$env:SystemRoot\System32;$env:SystemRoot;C:\Program Files\Graphviz\bin"; .\flowcharts-desktop.exe demo` | Starts and charts. `DISPLAY` and `XAUTHORITY` must be set in your session (`echo $DISPLAY`); in PowerShell the `PATH` change lasts for the session, so run it in a new terminal | | |
| PKG-15 | Without Graphviz (`Hide-Dot` in PowerShell, or a machine without Graphviz) | As APP-120: the app starts and explains that `dot` is missing | | |
| PKG-16 | Rename `engine` to `engine-off`, start | **Record.** Without uv on `PATH`: `Could not find the analysis engine…`. With uv on `PATH` the app falls back to `uv run --project <the build machine's checkout path>`, which does not exist here; see [Q-9](#8-open-questions-to-confirm) | | |
| PKG-17 | Run the integration test against the package from a checkout: `FLOWCHARTS_TEST_APP_DIR=<pkg>/bin ctest --test-dir build/desktop -R desktop-integration`; PowerShell: `$env:FLOWCHARTS_TEST_APP_DIR = '<pkg folder>'; ctest --test-dir build/desktop -C Release -R desktop-integration --output-on-failure` | Passes | | |

### 7.3 Location and paths

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| PKG-20 | Move the unpacked folder to a path with spaces and non-ASCII characters (`~/My Apps/flowcharts ä 日本/`, `C:\Users\<you>\Test Ö\flowcharts`) and start it | Works, including refresh | | |
| PKG-21 | Linux: start through a symlink (`ln -s <pkg>/bin/flowcharts-desktop ~/.local/bin/fcd && fcd`) | Starts and finds the engine and libraries | | – |
| PKG-22 | Windows: copy the folder to `C:\Program Files\flowcharts` (admin), run as a standard user | Starts; nothing needs to be written next to the program | – | |
| PKG-23 | Windows: unpack under a path near 260 characters | **Record** whether the app and the engine start | – | |
| PKG-24 | Windows: run from a network share (`\\server\share\flowcharts`) | **Record** | – | |

### 7.4 Platform specifics

| ID | Steps | Expected | L | W |
|---|---|---|---|---|
| PKG-30 | Windows: download the ZIP through a browser (it gets the *Mark of the Web*), extract with Explorer, run | SmartScreen may warn about an unrecognised app (the program is not signed, by design). **Record** the prompts for `flowcharts-desktop.exe` and for `engine\flowcharts-engine.exe`, and whether *Properties → Unblock* on the ZIP avoids them | – | |
| PKG-31 | Windows Defender / other antivirus: scan the folder, run the app | **Record** any detection (PyInstaller programs sometimes cause false positives) | – | |
| PKG-32 | Windows 10 and Windows 11 | Both start without installing a Visual C++ redistributable | – | |
| PKG-33 | Linux: a distribution with glibc older than 2.39 (Ubuntu 22.04, Debian 12) | Fails at start with a clear `GLIBC_2.3x not found` style message (documented limit); **record** it | | – |
| PKG-34 | Linux: a system without `libxcb-cursor0` (Fedora: `xcb-util-cursor`) | Qt reports that the `xcb` platform plugin could not be loaded and names the missing library; installing it fixes the start. **Record** the message. `ldd <pkg>/plugins/platforms/libqxcb.so \| grep 'not found'` lists every missing library at once | | – |
| PKG-35 | Linux: Fedora (or another non-Debian distribution) | Starts and charts | | – |

## 8. Open questions to confirm

These came up while writing this guide. Each could be a bug or a documentation gap; confirm
and report them.

| ID | Question | Where it shows |
|---|---|---|
| Q-3 | After a fatal engine error the graph area keeps its previous text (for example `Analysing source files…`); the error is only in Diagnostics and the status bar | APP-112 |
| Q-4 | Live refresh relies partly on `st_ctime` as the inode change time. On Windows it is the creation time, so a same-size edit with a restored timestamp may go unnoticed until Reload (Python has deprecated this meaning of `st_ctime` on Windows, so record the Python version) | APP-98 |
| Q-5 | Directory walks skip symlinked directories, but a Windows junction is not a symlink to `Path.is_symlink()`. A junction in a walked tree may be descended, and one pointing at an ancestor may loop | CLI-61 |
| Q-6 | A chain of about 400 `elif` branches is refused as "too deeply nested". The README's size section mentions only the node/edge limits | CLI-73 |
| Q-8 | `flowcharts-desktop.exe` is a GUI program: where do `--help`, `--version` and Qt's parse errors go on Windows? The package README says `--help` lists the options | APP-03, APP-06 |
| Q-9 | A package whose `engine` folder is missing falls back to `uv run --project <path baked in at build time>`; on another machine that path does not exist | PKG-16 |

Resolved since the guide was written: Q-1 (text outputs now use LF line endings on Windows
too), Q-2 (by design: `open` and `refresh` have no client deadline, because a hung engine
cannot be told from a slow one; `docs/desktop-protocol.md` now says so precisely) and Q-7 (the
missing-Graphviz hint suits the platform, and the README has Windows install steps). Their
tests above describe the current behaviour.

## 9. Recording results and reporting bugs

### 9.1 Results sheet

Copy this header into a spreadsheet or a Markdown file and add one row per test ID:

```text
Tester: …        Date: …        Commit / package: …
Linux: distro, version, session (X11/Wayland), scaling
Windows: edition, version/build, scaling, user type, shell
Versions: Python (uv run python -V), Qt, Graphviz (dot -V)
| ID | Linux | Windows | Notes / bug link |
```

### 9.2 Bug report

Report bugs as GitHub issues with:

- **Title**: the test ID and a short summary, for example `APP-97: locked file never comes back`.
- **Environment**: OS and version, desktop session or Windows build, display scaling, shell,
  Python version, commit or package name, Graphviz version (`dot -V`).
- **Steps**: the exact commands or clicks, starting from the fixtures.
- **Expected** (from this guide) and **actual** result, with the full message text, the exit
  code and a screenshot for UI problems.
- **Logs**: the CLI's stderr, or the Diagnostics pane's text (select all and copy).
- **Privacy**: issues are public. Replace user names, private project names and other
  sensitive parts of paths in commands, logs, Diagnostics text and screenshots before posting.
