flowcharts desktop
==================

Control-flow flowcharts and call graphs of Python code, in a desktop app that
updates as you edit. Project: https://github.com/juusolatva/flowcharts

Running
-------

  Windows:  flowcharts-desktop.exe
  Linux:    bin/flowcharts-desktop

Open files or a folder from the File menu, or name them on the command line:

  flowcharts-desktop path/to/project

`flowcharts-desktop --help` lists the chart options (--variables, --no-returns,
--exclude GLOB, ...). Nothing needs installing apart from Graphviz: the folder
can be unpacked anywhere and moved as a whole.

Requirements
------------

- Graphviz, with its `dot` program on PATH: https://graphviz.org/download/
  The app lays charts out with it and says so when it cannot find it.
- Windows: 64-bit Windows 10 or later.
- Linux: x86-64 with glibc 2.39 or later (for example Ubuntu 24.04 or Fedora
  40) and the X11 libraries a desktop normally has, including libxcb-cursor0
  and libxkbcommon-x11-0. Wayland desktops run it through XWayland.

Contents
--------

- The app and the Qt libraries it uses.
- engine/ (bin/engine/ on Linux): the analysis engine, which the app starts.

Licences
--------

flowcharts is under the MIT licence (LICENSE). The third-party software in this
package and its licences are listed in THIRD-PARTY-NOTICES.txt.
