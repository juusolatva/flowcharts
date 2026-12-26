"""Go frontend: parse a file with tree-sitter-go and build one chart per valid function."""

from __future__ import annotations

import unicodedata
from pathlib import PurePath, PurePosixPath

from tree_sitter import Node

from pyflowcharts.cfg.builder import ChartTooLarge, StrayLoopTransfer, build_chart
from pyflowcharts.frontends.base import Diagnostic, ParseResult, SourceError
from pyflowcharts.frontends.go.discovery import (
    Found,
    find_functions,
    package_name,
    parameters,
    returns,
)
from pyflowcharts.frontends.go.source import Source
from pyflowcharts.frontends.go.statements import convert_body, signature_label
from pyflowcharts.frontends.go.validate import Validation, validate
from pyflowcharts.ir import ChartOptions, Document, FunctionChart

TOO_DEEP = "code is too deeply nested to chart"


class GoFrontend:
    language = "go"
    extensions: tuple[str, ...] = (".go",)

    def parse(
        self,
        source: bytes,
        path: str,
        options: ChartOptions,
        key: PurePosixPath | None = None,
    ) -> ParseResult:
        src = Source.from_bytes(source, path)
        try:
            root = src.tree.root_node
            module_name = _module_name(root, path, key)
            functions = find_functions(root)
            validation = validate(src, functions, path)
            charts, warnings = _build_charts(functions, validation, src, path, options)
        except (RecursionError, MemoryError) as e:
            raise SourceError(path, TOO_DEEP) from e
        document = Document(
            source=path,
            language=self.language,
            functions=charts,
            module_name=module_name,
            module=None,
        )
        return ParseResult(document, tuple(warnings), src.text)


def _module_name(root: Node, path: str, key: PurePosixPath | None) -> str:
    fallback = key.as_posix() if key is not None else PurePath(path).stem
    return unicodedata.normalize("NFC", package_name(root) or fallback)


def _build_charts(
    functions: list[Found],
    validation: Validation,
    src: Source,
    path: str,
    options: ChartOptions,
) -> tuple[list[FunctionChart], list[Diagnostic]]:
    warnings = list(validation.skipped.values())
    charts: list[FunctionChart] = []
    for func in functions:
        if func.qualname in validation.skipped:
            continue
        chart, warning = _try_chart(func, src, path, options)
        if chart is not None:
            charts.append(chart)
        if warning is not None:
            warnings.append(warning)
    warnings.sort(key=lambda w: w.line or 0)
    if validation.outside is not None:
        warnings.insert(0, validation.outside)
    return charts, warnings


def _try_chart(
    func: Found,
    src: Source,
    path: str,
    options: ChartOptions,
) -> tuple[FunctionChart | None, Diagnostic | None]:
    try:
        return _chart(func, src, options), None
    except StrayLoopTransfer as e:
        message = f"syntax error in '{func.qualname}'; function skipped"
        return None, Diagnostic(path, e.loc.line, message, func.qualname)
    except ChartTooLarge as e:
        message = f"'{func.qualname}' is too large to chart ({e}); function skipped"
        return None, Diagnostic(path, func.node.start_point.row + 1, message, func.qualname)


def _chart(func: Found, src: Source, options: ChartOptions) -> FunctionChart:
    nodes, edges, calls = build_chart(
        func.qualname,
        signature_label(func.node, src, options),
        src.location(func.node),
        convert_body(func.node, src, options),
        options,
    )
    return FunctionChart(
        qualname=func.qualname,
        name=func.name,
        is_async=False,
        parameters=parameters(func.node, src),
        returns=returns(func.node, src),
        location=src.location(func.node),
        nodes=nodes,
        edges=edges,
        calls=calls,
    )
