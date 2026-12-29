"""The native GUI talks to an engine through a versioned, browser-independent protocol."""

import dataclasses
import io
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

import pytest

from flowcharts.desktop import worker
from flowcharts.desktop.worker import Session, serve
from flowcharts.ir import SCHEMA_VERSION
from flowcharts.serialize import from_json


def request(session, method, **params):
    return session.request({"protocol_version": 2, "id": 7, "method": method, "params": params})


def open_file(tmp_path, text="def f():\n    return 42\n\nf()\n", **kwargs):
    path = tmp_path / "café.py"
    path.write_text(text, encoding="utf-8")
    session = Session(**kwargs)
    result = request(session, "open", paths=[str(path)])
    assert result["ok"], result
    return session, path, result["result"]["snapshot"]


def test_open_reuses_ir_and_decoded_source(tmp_path):
    _, path, snapshot = open_file(tmp_path)
    assert snapshot["generation"] == 1
    assert snapshot["entries"][0]["source"] == str(path)
    document = snapshot["documents"][0]
    assert document["document"]["schema_version"] == SCHEMA_VERSION
    assert document["document"]["functions"][0]["qualname"] == "f"
    assert document["document"]["module"]["qualname"] == "<module>"
    assert document["source_text"] == path.read_text(encoding="utf-8")
    assert snapshot["edges"]


def test_snapshot_documents_round_trip_through_from_json(tmp_path):
    # The GUI reads the documented JSON shape; asdict must keep matching from_json.
    text = (
        "import os\n\n\ndef f(x):\n    for i in x:\n        os.getcwd()\n    return 1\n\n\nf(1)\n"
    )
    _, _, snapshot = open_file(tmp_path, text)
    document = snapshot["documents"][0]["document"]
    assert document["module"] is not None
    assert dataclasses.asdict(from_json(json.dumps(document))) == document


def test_source_uses_frontend_decoding_not_utf8_assumptions(tmp_path):
    path = tmp_path / "latin.py"
    path.write_bytes("# coding: latin-1\ndef f():\n    return 'é'\n".encode("latin-1"))
    result = request(Session(), "open", paths=[str(path)])
    assert "é" in result["result"]["snapshot"]["documents"][0]["source_text"]


def test_open_reports_errors_and_skipped_functions_without_crashing(tmp_path):
    _, _, snapshot = open_file(tmp_path, "def broken():\n    break\n")
    assert snapshot["entries"][0]["skipped"][0]["qualname"] == "broken"
    result = request(Session(), "open", paths=[str(tmp_path / "missing.py")])
    assert result["ok"]
    assert result["result"]["snapshot"]["entries"][0]["error"]


def test_empty_directory_can_be_opened(tmp_path):
    result = request(Session(), "open", paths=[str(tmp_path)])
    assert result["ok"]
    assert result["result"]["snapshot"]["documents"] == []


@pytest.mark.parametrize(
    "payload,code",
    [
        (None, "invalid_request"),
        ([], "invalid_request"),
        ({}, "invalid_request"),
        ({"protocol_version": True, "id": 1, "method": "open"}, "invalid_request"),
        ({"protocol_version": 99, "id": 1, "method": "open"}, "unsupported_protocol"),
        ({"protocol_version": 2, "id": True, "method": "open"}, "invalid_request"),
        ({"protocol_version": 2, "id": -1, "method": "open"}, "invalid_request"),
        ({"protocol_version": 2, "id": 1, "method": "open", "params": []}, "invalid_request"),
    ],
)
def test_invalid_envelopes(payload, code):
    response = Session().request(payload)
    assert response["protocol_version"] == 2
    assert response["ok"] is False
    assert response["error"]["code"] == code


@pytest.mark.parametrize("paths", [None, [], "a.py", [1], [""], [True]])
def test_open_validates_paths(paths):
    assert request(Session(), "open", paths=paths)["error"]["code"] == "invalid_request"


def test_unknown_method_and_requests_before_open():
    session = Session()
    assert request(session, "missing")["error"]["code"] == "unknown_method"
    assert request(session, "refresh")["error"]["code"] == "no_workspace"
    assert request(session, "graph", generation=1)["error"]["code"] == "no_workspace"


@pytest.mark.parametrize("method", ["open", "refresh", "graph"])
def test_unknown_parameters_are_not_silently_accepted(tmp_path, method):
    session, path, _ = open_file(tmp_path)
    params = {
        "open": {"paths": [str(path)]},
        "refresh": {},
        "graph": {"generation": 1, "document": None},
    }[method]
    response = request(session, method, **params, unsupported_option=True)
    assert response["ok"] is False
    assert response["error"]["code"] == "invalid_request"


@pytest.mark.parametrize("line", ["x" * 500, "é" * 80])
def test_oversized_request_is_drained_and_next_request_is_read(monkeypatch, line):
    from flowcharts.desktop import worker

    monkeypatch.setattr(worker, "MAX_REQUEST_BYTES", 128)
    valid = '{"protocol_version":2,"id":2,"method":"refresh"}'
    output = io.StringIO()
    serve(io.StringIO(line + "\n" + valid), output)
    responses = [json.loads(frame) for frame in output.getvalue().splitlines()]
    assert responses[0]["error"]["code"] == "invalid_request"
    assert responses[1]["id"] == 2
    assert responses[1]["error"]["code"] == "no_workspace"


def test_refresh_only_publishes_changed_snapshots(tmp_path):
    session, path, _ = open_file(tmp_path)
    assert request(session, "refresh")["result"] == {"changed": False}
    path.write_text("def replacement():\n    pass\n", encoding="utf-8")
    result = request(session, "refresh")["result"]
    assert result["changed"]
    assert result["snapshot"]["generation"] == 2
    assert result["snapshot"]["entries"][0]["functions"][0]["qualname"] == "replacement"


def test_graph_is_separate_layout_data_and_cached_per_snapshot(tmp_path):
    calls = []

    def layout(dot):
        calls.append(dot)
        return {"objects": [{"name": "f#start"}], "edges": []}

    session, path, snapshot = open_file(tmp_path, layout=layout)
    params = {"generation": 1, "document": 0, "qualname": "f"}
    first = request(session, "graph", **params)
    assert first["ok"]
    assert first["result"]["layout"]["objects"][0]["name"] == "f#start"
    assert "layout" not in snapshot["documents"][0]["document"]
    assert request(session, "graph", **params) == first
    assert len(calls) == 1
    path.write_text("def f():\n    return 123\n", encoding="utf-8")
    request(session, "refresh")
    assert request(session, "graph", **params)["error"]["code"] == "stale_generation"
    assert request(session, "graph", **(params | {"generation": 2}))["ok"]
    assert len(calls) == 2


def test_module_and_callgraph_use_existing_dot_backends(tmp_path):
    calls = []

    def layout(dot):
        calls.append(dot)
        return {}

    session, _, _ = open_file(tmp_path, layout=layout)
    assert request(session, "graph", generation=1, document=0, qualname="<module>")["ok"]
    assert "<module>#start" in calls[-1]
    assert request(session, "graph", generation=1, document=None)["ok"]
    assert "cluster_0" in calls[-1]
    assert request(session, "graph", generation=1, document=None, qualname=None)["ok"]


@pytest.mark.parametrize(
    "params,code",
    [
        ({}, "invalid_request"),
        ({"generation": True, "document": None}, "invalid_request"),
        ({"generation": 0, "document": None}, "stale_generation"),
        ({"generation": 1}, "invalid_request"),
        ({"generation": 1, "document": -1, "qualname": "f"}, "not_found"),
        ({"generation": 1, "document": True, "qualname": "f"}, "invalid_request"),
        ({"generation": 1, "document": "0", "qualname": "f"}, "invalid_request"),
        ({"generation": 1, "document": 0}, "invalid_request"),
        ({"generation": 1, "document": 0, "qualname": "missing"}, "not_found"),
        # the call graph names no chart
        ({"generation": 1, "document": None, "qualname": 3}, "invalid_request"),
        ({"generation": 1, "document": None, "qualname": "f"}, "invalid_request"),
    ],
)
def test_graph_validates_generation_and_identity(tmp_path, params, code):
    session, _, _ = open_file(tmp_path)
    assert request(session, "graph", **params)["error"]["code"] == code


def test_layout_error_does_not_end_session_or_poison_cache(tmp_path):
    from flowcharts.desktop.layout import LayoutError

    calls = 0

    def layout(dot):
        nonlocal calls
        calls += 1
        if calls == 1:
            raise LayoutError("dot failed")
        return {}

    session, _, _ = open_file(tmp_path, layout=layout)
    params = {"generation": 1, "document": 0, "qualname": "f"}
    assert request(session, "graph", **params)["error"]["message"] == "dot failed"
    assert request(session, "graph", **params)["ok"]


def test_stream_recovers_after_bad_json_and_preserves_unicode(tmp_path):
    path = tmp_path / "文件.py"
    path.write_text("def café():\n    pass\n", encoding="utf-8")
    payload = {"protocol_version": 2, "id": 42, "method": "open", "params": {"paths": [str(path)]}}
    output = io.StringIO()
    serve(io.StringIO("not json\n" + json.dumps(payload) + "\n"), output)
    responses = [json.loads(line) for line in output.getvalue().splitlines()]
    assert responses[0]["error"]["code"] == "invalid_request"
    assert responses[1]["id"] == 42
    assert responses[1]["ok"]
    assert "café" in output.getvalue()


def test_worker_entrypoint_uses_only_protocol_on_stdout():
    # Pytest's pythonpath setting is process-local; CI does not install the project.
    env = {**os.environ, "PYTHONPATH": os.pathsep.join(sys.path)}
    result = subprocess.run(
        [sys.executable, "-m", "flowcharts.desktop"],
        env=env,
        input='{"protocol_version":2,"id":1,"method":"refresh"}\n',
        capture_output=True,
        text=True,
        timeout=10,
        check=True,
    )
    assert len(result.stdout.splitlines()) == 1
    assert json.loads(result.stdout)["error"]["code"] == "no_workspace"
    assert result.stderr == ""


@pytest.mark.parametrize(
    "bad_frame",
    [b"\xff\n", b'{"method":"\xff"}\n', b"\xf0\x9f\n", b"\xff" * (2**20 + 10) + b"\n"],
    ids=["invalid-byte", "invalid-json-string", "truncated-codepoint", "oversized-invalid-frame"],
)
def test_worker_rejects_invalid_utf8_and_reads_next_frame(tmp_path, bad_frame):
    path = tmp_path / "café.py"
    path.write_text("def café():\n    pass\n", encoding="utf-8")
    opening = json.dumps(
        {"protocol_version": 2, "id": 1, "method": "open", "params": {"paths": [str(path)]}},
        ensure_ascii=False,
    ).encode("utf-8")
    result = subprocess.run(
        [sys.executable, "-m", "flowcharts.desktop"],
        env={**os.environ, "PYTHONPATH": os.pathsep.join(sys.path)},
        input=opening + b"\n" + bad_frame + b'{"protocol_version":2,"id":2,"method":"refresh"}\n',
        capture_output=True,
        timeout=10,
        check=False,
    )
    assert result.returncode == 0, result.stderr.decode("utf-8")
    responses = [json.loads(line) for line in result.stdout.splitlines()]
    assert len(responses) == 3
    assert responses[0]["ok"]
    assert responses[1]["error"]["code"] == "invalid_request"
    assert responses[1]["id"] is None
    assert responses[2]["id"] == 2
    assert responses[2]["result"] == {"changed": False}
    assert result.stderr == b""


@pytest.mark.skipif(shutil.which("dot") is None, reason="Graphviz not installed")
def test_real_layout_includes_native_drawing_geometry(tmp_path):
    session, _, _ = open_file(tmp_path)
    response = request(session, "graph", generation=1, document=0, qualname="f")
    assert response["ok"], response
    layout = response["result"]["layout"]
    assert layout["bb"]
    assert {n["name"] for n in layout["objects"]} >= {"f#start", "f#end"}
    assert layout["objects"][0]["_draw_"]
    assert layout["edges"][0]["_draw_"]
    # Graphviz JSON writes an unfilled spline as "b" and a filled one as "B" (like e/E, p/P),
    # unlike the xdot text format; the GUI's drawing parser relies on that.
    for edge in layout["edges"]:
        assert "b" in {op["op"] for op in edge["_draw_"]}
        assert "B" not in {op["op"] for op in edge["_draw_"]}


@pytest.mark.parametrize(
    ("failure", "message"),
    [
        ("missing", "Install Graphviz and make sure dot is on PATH"),
        ("timeout", "rendering took longer than 30 s"),
        ("exit", "bad graph"),
        ("invalid_json", "Graphviz returned invalid JSON layout data"),
        ("too_large", "too large to show .its layout is over 1 MiB"),
    ],
)
def test_layout_process_errors_are_actionable(monkeypatch, failure, message):
    from flowcharts.desktop import layout
    from flowcharts.desktop.layout import LayoutError, graphviz_layout

    monkeypatch.setattr(layout, "MAX_LAYOUT_BYTES", 1024 * 1024)

    def run(*args, **kwargs):
        assert args[0] == ["custom-dot", "-Tjson"]
        assert kwargs["timeout"] == 30
        if failure == "missing":
            raise FileNotFoundError("not installed")
        if failure == "timeout":
            raise subprocess.TimeoutExpired("dot", 30)
        if failure == "exit":
            return subprocess.CompletedProcess([], 1, b"", b"bad graph")
        if failure == "too_large":
            return subprocess.CompletedProcess([], 0, b"{}".ljust(1024 * 1024 + 1), b"")
        return subprocess.CompletedProcess([], 0, b"not json", b"")

    monkeypatch.setattr(subprocess, "run", run)
    with pytest.raises(LayoutError, match=message):
        graphviz_layout("digraph {}", dot="custom-dot")


def test_missing_graphviz_is_a_layout_error_for_each_request(tmp_path):
    from flowcharts.desktop.layout import graphviz_layout

    missing = tmp_path / "no-such-dot"
    session, _, _ = open_file(tmp_path, layout=lambda dot: graphviz_layout(dot, dot=str(missing)))
    params = {"generation": 1, "document": 0, "qualname": "f"}
    for _ in range(2):  # a failed layout is not cached
        error = request(session, "graph", **params)["error"]
        assert error["code"] == "layout_error"
        assert "Install Graphviz" in error["message"]


def test_version_one_is_unsupported() -> None:
    response = Session().request({"protocol_version": 1, "id": 1, "method": "open"})
    assert response["error"]["code"] == "unsupported_protocol"
    assert "Expected desktop protocol version 2" in response["error"]["message"]


LONG_SOURCE = "def f(alpha, beta):\n    total = alpha + beta\n    return total\n\n\nf(1, 2)\n"


def labels(snapshot: dict[str, Any]) -> list[str]:
    return [
        node["label"]
        for entry in snapshot["documents"]
        for chart in [*entry["document"]["functions"], entry["document"]["module"]]
        if chart
        for node in chart["nodes"]
    ]


def open_with(
    tmp_path: Path, text: str = LONG_SOURCE, **params: Any
) -> tuple[Session, Path, dict[str, Any]]:
    path = tmp_path / "m.py"
    path.write_text(text, encoding="utf-8")
    session = Session()
    response = request(session, "open", paths=[str(path)], **params)
    return session, path, response


def edit_and_refresh(session: Session, path: Path) -> dict[str, Any]:
    """Change the file and return the snapshot of the refresh that notices it."""
    path.write_text(LONG_SOURCE + "\n\nf(3, 4)\n", encoding="utf-8")
    os.utime(path, (1, 1))
    response = request(session, "refresh")
    for _ in range(20):
        if response["result"]["changed"]:
            break
        time.sleep(0.3)
        response = request(session, "refresh")
    assert response["result"]["changed"]
    return response["result"]["snapshot"]


def test_defaults_apply_without_options_or_exclude(tmp_path: Path) -> None:
    _, _, response = open_with(tmp_path)
    snapshot = response["result"]["snapshot"]
    doc = snapshot["documents"][0]["document"]
    assert doc["module"] is not None
    assert any("alpha" in label for label in labels(snapshot))


def test_show_parameters_false_removes_parameters_from_start_label(tmp_path: Path) -> None:
    _, _, on = open_with(tmp_path)
    _, _, off = open_with(tmp_path, options={"show_parameters": False})
    assert any("alpha" in label for label in labels(on["result"]["snapshot"]))
    assert not any("alpha" in label for label in labels(off["result"]["snapshot"]))


def test_show_module_false_drops_the_module_chart(tmp_path: Path) -> None:
    _, _, response = open_with(tmp_path, options={"show_module": False})
    assert response["result"]["snapshot"]["documents"][0]["document"]["module"] is None


def test_show_variables_true_adds_an_assignment_node(tmp_path: Path) -> None:
    _, _, off = open_with(tmp_path)
    _, _, on = open_with(tmp_path, options={"show_variables": True})
    before = len(labels(off["result"]["snapshot"]))
    assert len(labels(on["result"]["snapshot"])) > before


def test_max_label_length_truncates_labels(tmp_path: Path) -> None:
    text = "def f():\n    return 'x' * 1\n\n\nf()\n"
    _, _, response = open_with(tmp_path, text=text, options={"max_label_length": 8})
    found = labels(response["result"]["snapshot"])
    assert any(label.endswith("…") for label in found)
    assert all(len(line) <= 8 for label in found for line in label.splitlines())


def test_exclude_skips_matching_files_in_a_directory(tmp_path: Path) -> None:
    (tmp_path / "keep.py").write_text("def a():\n    pass\n", encoding="utf-8")
    (tmp_path / "skip.py").write_text("def b():\n    pass\n", encoding="utf-8")
    session = Session()
    response = request(session, "open", paths=[str(tmp_path)], exclude=["skip.py"])
    docs = response["result"]["snapshot"]["documents"]
    assert [Path(d["document"]["source"]).name for d in docs] == ["keep.py"]


def test_refresh_keeps_the_options_of_the_last_open(tmp_path: Path) -> None:
    session, path, _ = open_with(tmp_path, options={"show_module": False})
    assert edit_and_refresh(session, path)["documents"][0]["document"]["module"] is None


def test_failed_open_keeps_the_previous_workspace(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    session, path, _ = open_with(tmp_path, options={"show_module": False})

    def broken(_snapshot: object) -> dict[str, Any]:
        raise RuntimeError("snapshot failed")

    with monkeypatch.context() as patch:
        patch.setattr(worker, "_snapshot", broken)
        response = request(session, "open", paths=[str(path)])
    assert response["error"]["code"] == "internal_error"
    # The refresh still comes from the first open, with its options.
    assert edit_and_refresh(session, path)["documents"][0]["document"]["module"] is None


@pytest.mark.parametrize(
    "params",
    [
        {"options": []},
        {"options": "x"},
        {"options": {"unknown": True}},
        {"options": {"show_variables": "yes"}},
        {"options": {"show_module": 1}},
        {"options": {"max_label_length": True}},
        {"options": {"max_label_length": 0}},
        {"options": {"max_label_length": -1}},
        {"options": {"max_label_length": 1.5}},
        {"exclude": "a"},
        {"exclude": [1]},
        {"exclude": [""]},
        {"exclude": ["/"]},
        {"exclude": ["a\0b"]},
    ],
)
def test_invalid_options_and_exclude_are_rejected(tmp_path: Path, params: dict[str, Any]) -> None:
    _, _, response = open_with(tmp_path, **params)
    assert response["ok"] is False
    assert response["error"]["code"] == "invalid_request"


def test_open_and_refresh_go_package_directory(tmp_path: Path) -> None:
    auth = tmp_path / "internal/auth"
    auth.mkdir(parents=True)
    login = auth / "login.go"
    login.write_text("package auth\nfunc Login() { sign() }\n", encoding="utf-8")
    (auth / "token.go").write_text("package auth\nfunc sign() {}\n", encoding="utf-8")
    (auth / "auth_test.go").write_text("package auth_test\nfunc TestL() {}\n", encoding="utf-8")
    vendor = tmp_path / "vendor/dep"
    vendor.mkdir(parents=True)
    (vendor / "dep.go").write_text("package dep\nfunc Dep() {}\n", encoding="utf-8")
    session = Session()
    response = request(session, "open", paths=[str(tmp_path)], exclude=["*_test.go"])
    assert response["ok"] is True
    docs = response["result"]["snapshot"]["documents"]
    assert [Path(d["document"]["source"]).name for d in docs] == ["login.go", "token.go"]
    call = docs[0]["document"]["functions"][0]["calls"][0]
    assert call["target"] == {"module": "internal/auth", "qualname": "sign"}
    login.write_text("package auth\nfunc Login() { sign() }\nfunc Ok() {}\n", encoding="utf-8")
    os.utime(login, (1, 1))
    refreshed = request(session, "refresh")
    for _ in range(20):
        if refreshed["result"]["changed"]:
            break
        time.sleep(0.3)
        refreshed = request(session, "refresh")
    assert refreshed["result"]["changed"]
    snap = refreshed["result"]["snapshot"]
    assert [f["qualname"] for f in snap["documents"][0]["document"]["functions"]] == ["Login", "Ok"]
