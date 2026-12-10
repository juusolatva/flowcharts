"""Versioned JSON-lines engine protocol. stdin/stdout only; no HTTP or GUI dependencies."""

from __future__ import annotations

import argparse
import dataclasses
import json
import sys
import traceback
from collections.abc import Callable, Iterator, Sequence
from pathlib import Path
from typing import Any, BinaryIO, TextIO

from pyflowcharts.backends.callgraph import to_callgraph_dot
from pyflowcharts.backends.dot import to_dot
from pyflowcharts.cli_options import exclude_pattern
from pyflowcharts.desktop.layout import LayoutError, graphviz_layout
from pyflowcharts.explorer.workspace import Snapshot, Workspace, snapshot_json
from pyflowcharts.ir import ChartOptions, Document
from pyflowcharts.text import escape_surrogates

PROTOCOL_VERSION = 2
MAX_REQUEST_BYTES = 1024 * 1024
_NEWLINES = ("\n", b"\n")
_BOOL_OPTIONS = frozenset({"show_variables", "show_parameters", "show_returns", "show_module"})
_OPTION_KEYS = _BOOL_OPTIONS | {"max_label_length"}
_PARAMS: dict[str, frozenset[str]] = {
    "open": frozenset({"paths", "options", "exclude"}),
    "refresh": frozenset(),
    "graph": frozenset({"generation", "document", "qualname"}),
}


class ProtocolError(Exception):
    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code


def _error(request_id: int | None, code: str, message: str) -> dict[str, Any]:
    return {
        "protocol_version": PROTOCOL_VERSION,
        "id": request_id,
        "ok": False,
        "error": {"code": code, "message": message},
    }


def _snapshot(snapshot: Snapshot) -> dict[str, Any]:
    return snapshot_json(snapshot) | {
        "documents": [
            {"document": dataclasses.asdict(doc), "source_text": result.source_text}
            for doc, result in zip(snapshot.documents, snapshot.results, strict=True)
        ]
    }


class Session:
    """A persistent workspace and a layout cache, owned by one protocol reader."""

    def __init__(self, *, layout: Callable[[str], dict[str, Any]] = graphviz_layout) -> None:
        self._workspace: Workspace | None = None
        self._layout = layout
        self._cache: dict[tuple[int | None, str], dict[str, Any]] = {}

    def request(self, payload: Any) -> dict[str, Any]:
        request_id = None
        try:
            if not isinstance(payload, dict):
                raise ProtocolError("invalid_request", "Expected an object")
            request_id = _request_id(payload)
            method, params = _method_and_params(payload)
            result = self._dispatch(method, params)
        except ProtocolError as error:
            return _error(request_id, error.code, str(error))
        except LayoutError as error:
            return _error(request_id, "layout_error", str(error))
        except Exception as error:  # noqa: BLE001 - one failed request must not end the session
            traceback.print_exc(file=sys.stderr)  # stdout carries only protocol frames
            return _error(request_id, "internal_error", f"{type(error).__name__}: {error}")
        return {
            "protocol_version": PROTOCOL_VERSION,
            "id": request_id,
            "ok": True,
            "result": result,
        }

    def _dispatch(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
        if method in _PARAMS and (unknown := params.keys() - _PARAMS[method]):
            raise ProtocolError(
                "invalid_request", f"Unknown parameters: {', '.join(sorted(unknown))}"
            )
        match method:
            case "open":
                paths = _open_paths(params)
                exclude = _open_exclude(params)
                options = _open_options(params)
                workspace = Workspace(paths, exclude, options)
                # A failed open leaves the previous workspace in place.
                snapshot = _snapshot(workspace.current())
                self._workspace = workspace
                self._cache.clear()
                return {"snapshot": snapshot}
            case "refresh":
                workspace = self._require_workspace()
                if not workspace.refresh():
                    return {"changed": False}
                self._cache.clear()
                return {"changed": True, "snapshot": _snapshot(workspace.current())}
            case "graph":
                return self._graph(params)
            case _:
                raise ProtocolError("unknown_method", f"Unknown method: {method}")

    def _require_workspace(self) -> Workspace:
        if self._workspace is None:
            raise ProtocolError("no_workspace", "Open files or a directory first")
        return self._workspace

    def _graph(self, params: dict[str, Any]) -> dict[str, Any]:
        snapshot = self._require_workspace().current()
        generation = params.get("generation")
        if type(generation) is not int:
            raise ProtocolError("invalid_request", "generation must be an integer")
        if generation != snapshot.generation:
            raise ProtocolError(
                "stale_generation", "The workspace changed; request its current graph"
            )
        key = _chart_key(params)
        if key not in self._cache:
            self._cache[key] = self._layout(_dot_source(snapshot.documents, *key))
        return {"generation": snapshot.generation, "layout": self._cache[key]}


def _request_id(payload: dict[str, Any]) -> int:
    candidate = payload.get("id")
    if type(candidate) is not int or not 0 <= candidate <= 2**53 - 1:
        raise ProtocolError("invalid_request", "id must be a non-negative safe integer")
    return candidate


def _method_and_params(payload: dict[str, Any]) -> tuple[str, dict[str, Any]]:
    version = payload.get("protocol_version")
    if type(version) is not int:
        raise ProtocolError("invalid_request", "protocol_version must be an integer")
    if version != PROTOCOL_VERSION:
        raise ProtocolError(
            "unsupported_protocol", f"Expected desktop protocol version {PROTOCOL_VERSION}"
        )
    method, params = payload.get("method"), payload.get("params", {})
    if not isinstance(method, str) or not isinstance(params, dict):
        raise ProtocolError("invalid_request", "Expected method string and params object")
    return method, params


def _valid_path(path: Any) -> bool:
    return isinstance(path, str) and bool(path) and "\0" not in path


def _open_paths(params: dict[str, Any]) -> list[Path]:
    paths = params.get("paths")
    if not isinstance(paths, list) or not paths or not all(_valid_path(p) for p in paths):
        raise ProtocolError("invalid_request", "paths must be a non-empty array of paths")
    return [Path(p) for p in paths]


def _open_exclude(params: dict[str, Any]) -> list[str]:
    patterns = params.get("exclude", [])
    if not isinstance(patterns, list) or not all(_valid_exclude(p) for p in patterns):
        raise ProtocolError(
            "invalid_request", "exclude must be an array of non-empty patterns without NUL"
        )
    return list(patterns)


def _valid_exclude(pattern: Any) -> bool:
    if not isinstance(pattern, str) or "\0" in pattern:
        return False
    try:
        exclude_pattern(pattern)
    except argparse.ArgumentTypeError:
        return False
    return True


def _option_error(key: str, expected: str) -> ProtocolError:
    return ProtocolError("invalid_request", f"options.{key} must be {expected}")


def _check_option(key: str, value: Any) -> None:
    if key in _BOOL_OPTIONS:
        if type(value) is not bool:
            raise _option_error(key, "a boolean")
    elif not _is_positive_int(value):
        raise _option_error(key, "an integer of at least 1")


def _is_positive_int(value: Any) -> bool:
    return type(value) is int and value >= 1


def _open_options(params: dict[str, Any]) -> ChartOptions:
    given = params.get("options", {})
    if not isinstance(given, dict):
        raise ProtocolError("invalid_request", "options must be an object")
    if unknown := given.keys() - _OPTION_KEYS:
        raise ProtocolError("invalid_request", f"Unknown options: {', '.join(sorted(unknown))}")
    for key, value in given.items():
        _check_option(key, value)
    return dataclasses.replace(ChartOptions(), **given)


def _chart_key(params: dict[str, Any]) -> tuple[int | None, str]:
    """The (document index, qualname) of the requested graph; index None is the call graph."""
    if "document" not in params:
        raise ProtocolError("invalid_request", "document is required (null means call graph)")
    index = params["document"]
    qualname = params.get("qualname")
    if index is None:
        if qualname is not None:
            raise ProtocolError("invalid_request", "The call graph takes no qualname")
        return None, ""
    if type(index) is not int or not isinstance(qualname, str) or not qualname:
        raise ProtocolError("invalid_request", "Expected document integer and qualname string")
    return index, qualname


def _dot_source(documents: Sequence[Document], index: int | None, qualname: str) -> str:
    """The DOT for one chart, or for the call graph when index is None."""
    if index is None:
        return to_callgraph_dot(list(documents))
    if not 0 <= index < len(documents):
        raise ProtocolError("not_found", "Document not found")
    doc = documents[index]
    charts = [*doc.functions, *([doc.module] if doc.module is not None else [])]
    chart = next((c for c in charts if c.qualname == qualname), None)
    if chart is None:
        raise ProtocolError("not_found", "Chart not found")
    return to_dot(chart)


def _frames(input_stream: BinaryIO | TextIO) -> Iterator[bytes | str | None]:
    """Yield each request line without its newline; None for an oversized line, drained."""
    while line := input_stream.readline(MAX_REQUEST_BYTES + 2):
        body = line[:-1] if line[-1:] in _NEWLINES else line
        size = len(body) if isinstance(body, bytes) else len(body.encode("utf-8", "surrogatepass"))
        if size <= MAX_REQUEST_BYTES:
            yield body
            continue
        while line and line[-1:] not in _NEWLINES:
            line = input_stream.readline(MAX_REQUEST_BYTES + 2)
        yield None


def _respond(session: Session, body: bytes | str | None) -> dict[str, Any]:
    if body is None:
        return _error(None, "invalid_request", "Request exceeds 1 MiB")
    try:
        payload = json.loads(body.decode("utf-8") if isinstance(body, bytes) else body)
    except (ValueError, RecursionError):
        return _error(None, "invalid_request", "Expected one UTF-8 JSON object per line")
    return session.request(payload)


def _encode(response: dict[str, Any]) -> str:
    return escape_surrogates(json.dumps(response, ensure_ascii=False, separators=(",", ":")))


def serve(
    input_stream: BinaryIO | TextIO, output_stream: TextIO, session: Session | None = None
) -> None:
    """One response per line, including malformed requests. EOF shuts down the worker."""
    session = session or Session()
    for body in _frames(input_stream):
        output_stream.write(_encode(_respond(session, body)) + "\n")
        output_stream.flush()
