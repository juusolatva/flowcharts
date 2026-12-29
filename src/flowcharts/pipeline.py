"""Parse the inputs of a run and link their calls; shared by the CLI and the desktop engine."""

from __future__ import annotations

from dataclasses import dataclass, replace
from pathlib import Path, PurePosixPath

from flowcharts.calls import link
from flowcharts.frontends import SourceError, frontend_for_path
from flowcharts.frontends.base import ParseResult
from flowcharts.inputs import Input
from flowcharts.ir import ChartOptions

# Parsing takes a few hundred times a file's size in memory, so a crafted file could exhaust it.
# The largest Go files seen in real code (generated tables) are around 6 MB.
MAX_SOURCE_BYTES = 8 * 1024 * 1024


@dataclass(frozen=True)
class Parsed:
    results: list[tuple[Input, ParseResult]]
    read_errors: list[str]  # user-facing messages, in input order
    errors: dict[Path, str]  # the same messages by file


def parse_all(inputs: list[Input], options: ChartOptions) -> Parsed:
    """Parse every input in order and link the calls across the run. Files that could not
    be read are reported in ``read_errors``/``errors``; nothing is printed."""
    parsed: list[tuple[Input, ParseResult]] = []
    read_errors: list[str] = []
    errors: dict[Path, str] = {}
    for item in inputs:
        try:
            parsed.append((item, _parse_file(item.path, options, item.key)))
        except SourceError as err:
            read_errors.append(str(err))
            errors[item.path] = str(err)
    linked = link([result.document for _, result in parsed])
    results = [
        (item, replace(result, document=doc))
        for (item, result), doc in zip(parsed, linked, strict=True)
    ]
    return Parsed(results, read_errors, errors)


def _parse_file(path: Path, options: ChartOptions, key: PurePosixPath) -> ParseResult:
    frontend = frontend_for_path(path)
    try:
        with path.open("rb") as file:
            source = file.read(MAX_SOURCE_BYTES + 1)  # not by stat(): a device has no size
    except FileNotFoundError:
        raise SourceError(str(path), "no such file") from None
    except OSError as err:
        raise SourceError(str(path), err.strerror or str(err)) from None
    if len(source) > MAX_SOURCE_BYTES:
        raise SourceError(str(path), f"file is larger than {MAX_SOURCE_BYTES >> 20} MiB")
    return frontend.parse(source, str(path), options, key)
