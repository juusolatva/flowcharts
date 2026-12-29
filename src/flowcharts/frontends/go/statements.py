"""Convert tree-sitter Go statement nodes into model statements for the shared builder."""

from __future__ import annotations

from dataclasses import replace

from tree_sitter import Node

from flowcharts.cfg.builder import StrayLoopTransfer
from flowcharts.cfg.model import (
    Arm,
    Block,
    Branch,
    Break,
    CallSite,
    Continue,
    Fallthrough,
    Loop,
    Step,
    Stmt,
    Terminal,
)
from flowcharts.frontends.go.calls import Resolver, call_roots
from flowcharts.frontends.go.discovery import Found
from flowcharts.frontends.go.nodes import (
    BUILTINS,
    block_nodes,
    case_nodes,
    contains_call,
    decl_has_call,
    decl_names,
    expr_list_names,
    field_text,
    is_always_true,
    is_hidden_step,
    is_panic_call,
    label_target,
    labeled_inner,
    name_text,
    package_shadowed,
    root_of,
    signature_shadowed,
)
from flowcharts.frontends.go.source import Source, named
from flowcharts.ir import ChartOptions, NodeKind, SourceLocation


def convert_body(
    func: Node,
    src: Source,
    options: ChartOptions,
    resolver: Resolver | None = None,
) -> Block:
    """The function or method body as model statements."""
    scope = resolver.scope_for(func) if resolver is not None else None
    package = resolver.package_shadowed if resolver is not None else package_shadowed(root_of(func))
    return _Converter(src, options, resolver, scope).block(
        func.child_by_field_name("body"), package | signature_shadowed(func)
    )


def signature_label(func: Node, src: Source, options: ChartOptions) -> str:
    """Start-node signature label, respecting ``options.show_parameters``."""
    parts = ["func"]
    if (receiver := func.child_by_field_name("receiver")) is not None:
        parts.append(src.source_text(receiver))
    name = field_text(func, "name", src)
    type_params = field_text(func, "type_parameters", src)
    if not options.show_parameters:
        parts.append(f"{name}{type_params}(...)")
        return " ".join(parts)
    params = field_text(func, "parameters", src)
    parts.append(f"{name}{type_params}{params}")
    if (result := func.child_by_field_name("result")) is not None:
        parts.append(src.source_text(result))
    return " ".join(parts)


class _Converter:
    def __init__(
        self,
        src: Source,
        options: ChartOptions,
        resolver: Resolver | None = None,
        scope: Found | None = None,
    ) -> None:
        self.src = src
        self.options = options
        self.resolver = resolver
        self.scope = scope
        self._in_expr_switch = False

    def _calls(self, node: Node) -> tuple[CallSite, ...]:
        if self.resolver is None:
            return ()
        return self.resolver.sites(call_roots(node), self.scope)

    def block(self, block: Node | None, shadowed: frozenset[str]) -> Block:
        return self.stmts(block_nodes(block), shadowed)

    def stmts(self, nodes: list[Node], shadowed: frozenset[str]) -> Block:
        scope = set(shadowed)
        out: list[Stmt] = []
        for node in nodes:
            out.extend(self.stmt(node, frozenset(scope)))
            scope.update(decl_names(node) & BUILTINS)
        return tuple(out)

    def stmt(self, node: Node, shadowed: frozenset[str]) -> list[Stmt]:
        match node.type:
            case "block":
                return self._nested_block(node, shadowed)
            case "if_statement":
                return self._if(node, shadowed)
            case "for_statement":
                return [self._for(node, shadowed)]
            case "expression_switch_statement":
                return self._expr_switch(node, shadowed)
            case "type_switch_statement":
                return self._type_switch(node, shadowed)
            case "select_statement":
                return [self._select(node, shadowed)]
            case "labeled_statement":
                return self._labeled(node, shadowed)
            case _:
                return self._simple_stmt(node, shadowed)

    def _simple_stmt(self, node: Node, shadowed: frozenset[str]) -> list[Stmt]:
        loc = self.src.location(node)
        calls = self._calls(node)
        match node.type:
            case "empty_statement":
                return []
            case "short_var_declaration" | "assignment_statement":
                hidden = not contains_call(node.child_by_field_name("right"))
                return [Step(self.src.source_text(node), loc, hidden=hidden, calls=calls)]
            case "inc_statement" | "dec_statement":
                return [
                    Step(
                        self.src.source_text(node),
                        loc,
                        hidden=not contains_call(node),
                        calls=calls,
                    )
                ]
            case "var_declaration" | "const_declaration":
                return [
                    Step(
                        self.src.source_text(node),
                        loc,
                        hidden=not decl_has_call(node),
                        calls=calls,
                    )
                ]
            case "expression_statement":
                return [self._expression(node, loc, shadowed)]
            case (
                "return_statement"
                | "break_statement"
                | "continue_statement"
                | "fallthrough_statement"
            ):
                return [self._jump(node, loc)]
            case _:
                return [Step(self.src.source_text(node), loc, calls=calls)]

    def _jump(self, node: Node, loc: SourceLocation) -> Stmt:
        match node.type:
            case "return_statement":
                return self._return(node, loc)
            case "break_statement":
                return Break(loc, label_target(node))
            case "continue_statement":
                return Continue(loc, label_target(node))
            case _:
                return self._fallthrough(loc)

    def _fallthrough(self, loc: SourceLocation) -> Fallthrough:
        if not self._in_expr_switch:
            raise StrayLoopTransfer("fallthrough", loc)
        return Fallthrough(loc)

    def _labeled(self, node: Node, shadowed: frozenset[str]) -> list[Stmt]:
        label = name_text(node.child_by_field_name("label")) or None
        inner = labeled_inner(node)
        if inner is None:
            return []
        match inner.type:
            case "for_statement":
                return [self._for(inner, shadowed, label)]
            case "expression_switch_statement":
                return self._expr_switch(inner, shadowed, label)
            case "type_switch_statement":
                return self._type_switch(inner, shadowed, label)
            case "select_statement":
                return [self._select(inner, shadowed, label)]
            case _:
                return self.stmt(inner, shadowed)

    def _nested_block(self, node: Node, shadowed: frozenset[str]) -> list[Stmt]:
        """Preserve the per-block reveal rule before flattening into the enclosing block."""
        inner = self.block(node, shadowed)
        if not inner:
            return []
        if all(is_hidden_step(s) for s in inner):
            return [replace(s, hidden=False) for s in inner if isinstance(s, Step)]
        return list(inner)

    def _return(self, node: Node, loc: SourceLocation) -> Terminal:
        calls = self._calls(node)
        values = named(node)
        if not values or not self.options.show_returns:
            return Terminal(NodeKind.RETURN, "return", loc, calls=calls)
        return Terminal(
            NodeKind.RETURN, f"return {self.src.source_text(values[0])}", loc, calls=calls
        )

    def _expression(self, node: Node, loc: SourceLocation, shadowed: frozenset[str]) -> Stmt:
        calls = self._calls(node)
        children = named(node)
        is_panic = "panic" not in shadowed and len(children) == 1 and is_panic_call(children[0])
        if is_panic:
            return Terminal(NodeKind.RAISE, self.src.source_text(node), loc, calls=calls)
        return Step(self.src.source_text(node), loc, calls=calls)

    def _with_init(self, node: Node, shadowed: frozenset[str]) -> tuple[list[Stmt], frozenset[str]]:
        scope = set(shadowed)
        out: list[Stmt] = []
        if (init := node.child_by_field_name("initializer")) is not None:
            out.extend(self.stmt(init, frozenset(scope)))
            scope.update(decl_names(init) & BUILTINS)
        return out, frozenset(scope)

    def _if(self, node: Node, shadowed: frozenset[str]) -> list[Stmt]:
        out, inner_shadowed = self._with_init(node, shadowed)
        arms = [Arm("True", self.block(node.child_by_field_name("consequence"), inner_shadowed))]
        default: str | None = "False"
        if (alt := node.child_by_field_name("alternative")) is not None:
            default = None
            alt_body = (
                tuple(self._if(alt, inner_shadowed))
                if alt.type == "if_statement"
                else self.block(alt, inner_shadowed)
            )
            arms.append(Arm("False", alt_body))
        cond = self._text(node, "condition")
        calls = self._calls(node)
        out.append(Branch(f"if {cond}", self.src.location(node), tuple(arms), default, calls=calls))
        return out

    def _for(self, node: Node, shadowed: frozenset[str], label: str | None = None) -> Loop:
        loc = self.src.location(node)
        body_node = node.child_by_field_name("body")
        clause = next((c for c in named(node) if c.type != "block"), None)
        if clause is None:
            return Loop("for", loc, "True", None, self.block(body_node, shadowed), (), name=label)
        if clause.type == "range_clause":
            text = f"for {self.src.source_text(clause)}"
            inner_shadowed = shadowed | (decl_names(clause) & BUILTINS)
            body = self.block(body_node, inner_shadowed)
            return Loop(text, loc, "next", "done", body, (), calls=self._calls(node), name=label)
        return self._cond_for(node, clause, shadowed, label)

    def _cond_for(
        self,
        node: Node,
        clause: Node,
        shadowed: frozenset[str],
        label: str | None = None,
    ) -> Loop:
        loc = self.src.location(node)
        text = f"for {self.src.source_text(clause)}"
        body_node = node.child_by_field_name("body")
        inner_shadowed = shadowed
        cond: Node | None = clause
        if clause.type == "for_clause":
            init = clause.child_by_field_name("initializer")
            if init is not None:
                inner_shadowed = shadowed | (decl_names(init) & BUILTINS)
            cond = clause.child_by_field_name("condition")
        always_true = "true" not in inner_shadowed and is_always_true(cond)
        exit_label = None if cond is None or always_true else "False"
        body = self.block(body_node, inner_shadowed)
        return Loop(text, loc, "True", exit_label, body, (), calls=self._calls(node), name=label)

    def _case_body(self, case: Node, shadowed: frozenset[str], allow_fallthrough: bool) -> Block:
        saved = self._in_expr_switch
        self._in_expr_switch = allow_fallthrough
        try:
            return self.stmts(case_nodes(case), shadowed)
        finally:
            self._in_expr_switch = saved

    def _expr_switch(
        self,
        node: Node,
        shadowed: frozenset[str],
        label: str | None = None,
    ) -> list[Stmt]:
        out, inner_shadowed = self._with_init(node, shadowed)
        value = self._text(node, "value")
        header = f"switch {value}" if value else "switch"
        arms: list[Arm] = []
        has_default = False
        for child in named(node):
            if child.type == "expression_case":
                edge = f"case {self._text(child, 'value')}"
                arms.append(Arm(edge, self._case_body(child, inner_shadowed, True)))
            elif child.type == "default_case":
                has_default = True
                arms.append(Arm("default", self._case_body(child, inner_shadowed, True)))
        default = None if has_default else "default"
        loc = self.src.location(node)
        calls = self._calls(node)
        out.append(
            Branch(header, loc, tuple(arms), default, calls=calls, breakable=True, name=label)
        )
        return out

    def _type_switch(
        self,
        node: Node,
        shadowed: frozenset[str],
        label: str | None = None,
    ) -> list[Stmt]:
        out, inner_shadowed = self._with_init(node, shadowed)
        alias = node.child_by_field_name("alias")
        if alias is not None:
            inner_shadowed = inner_shadowed | (expr_list_names(alias) & BUILTINS)
        value = self._text(node, "value")
        header = (
            f"switch {self.src.source_text(alias)} := {value}.(type)"
            if alias is not None
            else f"switch {value}.(type)"
        )
        arms, has_default = self._type_arms(node, inner_shadowed)
        default = None if has_default else "default"
        loc = self.src.location(node)
        calls = self._calls(node)
        out.append(
            Branch(header, loc, tuple(arms), default, calls=calls, breakable=True, name=label)
        )
        return out

    def _type_arms(self, node: Node, shadowed: frozenset[str]) -> tuple[list[Arm], bool]:
        arms: list[Arm] = []
        has_default = False
        for child in named(node):
            if child.type == "type_case":
                types = [
                    self.src.source_text(t)
                    for t in child.children_by_field_name("type")
                    if t.is_named
                ]
                arms.append(
                    Arm("case " + ", ".join(types), self._case_body(child, shadowed, False))
                )
            elif child.type == "default_case":
                has_default = True
                arms.append(Arm("default", self._case_body(child, shadowed, False)))
        return arms, has_default

    def _select(
        self,
        node: Node,
        shadowed: frozenset[str],
        label: str | None = None,
    ) -> Branch:
        arms: list[Arm] = []
        for child in named(node):
            if child.type == "communication_case":
                comm = child.child_by_field_name("communication")
                case_shadowed = shadowed | (decl_names(comm) & BUILTINS) if comm else shadowed
                edge = f"case {self.src.source_text(comm)}" if comm is not None else "case"
                arms.append(Arm(edge, self._case_body(child, case_shadowed, False)))
            elif child.type == "default_case":
                arms.append(Arm("default", self._case_body(child, shadowed, False)))
        return Branch(
            "select",
            self.src.location(node),
            tuple(arms),
            None,
            calls=self._calls(node),
            breakable=True,
            name=label,
        )

    def _text(self, node: Node, field: str) -> str:
        return field_text(node, field, self.src)
