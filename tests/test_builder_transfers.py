"""Builder tests for breakable branches, labeled loop/branch transfers, and fallthrough."""

import pytest
from conftest import assert_graph_integrity, flow

from pyflowcharts.cfg.builder import StrayLoopTransfer, build_chart
from pyflowcharts.cfg.model import (
    Arm,
    Block,
    Branch,
    Break,
    Continue,
    Fallthrough,
    Loop,
    Step,
    Try,
)
from pyflowcharts.ir import ChartOptions, FunctionChart, SourceLocation

LOC = SourceLocation(1, 0, 1, 10)


def at(line: int, col: int = 4) -> SourceLocation:
    return SourceLocation(line, col, line, col + 1)


def chart(body: Block, **opts) -> FunctionChart:
    nodes, edges, calls = build_chart("f", "def f()", LOC, body, ChartOptions(**opts))
    return FunctionChart(
        qualname="f",
        name="f",
        is_async=False,
        parameters=[],
        returns=None,
        location=LOC,
        nodes=nodes,
        edges=edges,
        calls=calls,
    )


def try_finally(line: int, body: Block, finalbody: Block) -> Try:
    return Try(at(line), body, (), (), finalbody)


def test_break_in_breakable_branch_exits_branch_not_enclosing_loop():
    switch = Branch(
        "switch x",
        at(3),
        (
            Arm("case 1", (Step("a()", at(4)), Break(at(5)), Step("dead()", at(6)))),
            Arm("default", (Step("b()", at(7)),)),
        ),
        None,
        breakable=True,
    )
    loop = Loop("for c", at(2), "True", "False", (switch, Step("after_switch()", at(8))), ())
    c = chart((loop, Step("after_loop()", at(9))))
    assert_graph_integrity(c)
    f = flow(c)
    assert {
        ("a()", "after_switch()", None),
        ("b()", "after_switch()", None),
        ("after_switch()", "for c", None),
        ("for c", "after_loop()", "False"),
    } <= f
    assert ("a()", "after_loop()", None) not in f
    assert not any(t == "dead()" for _, t, _ in f)


def test_continue_in_breakable_branch_targets_enclosing_loop():
    switch = Branch(
        "switch x",
        at(3),
        (Arm("case 1", (Step("a()", at(4)), Continue(at(5)))),),
        "default",
        breakable=True,
    )
    loop = Loop("for c", at(2), "True", "False", (switch, Step("after_switch()", at(6))), ())
    f = flow(chart((loop,)))
    assert ("a()", "for c", None) in f
    assert ("a()", "after_switch()", None) not in f
    assert ("switch x", "after_switch()", "default") in f


def test_labeled_break_and_continue_across_nested_loops_and_switch():
    switch = Branch(
        "switch x",
        at(4),
        (
            Arm("case 1", (Step("stop()", at(5)), Break(at(6), target="outer"))),
            Arm("case 2", (Step("next_outer()", at(7)), Continue(at(8), target="outer"))),
            Arm("case 3", (Step("stop_inner()", at(9)), Break(at(10), target="inner"))),
        ),
        "default",
        breakable=True,
    )
    inner = Loop(
        "for j",
        at(3),
        "True",
        "False",
        (switch, Step("after_switch()", at(11))),
        (),
        name="inner",
    )
    outer = Loop(
        "for i",
        at(2),
        "True",
        "False",
        (inner, Step("after_inner()", at(12))),
        (),
        name="outer",
    )
    c = chart((outer, Step("done()", at(13))))
    assert_graph_integrity(c)
    f = flow(c)
    assert ("stop()", "done()", None) in f
    assert ("stop()", "after_inner()", None) not in f
    assert ("next_outer()", "for i", None) in f
    assert ("next_outer()", "for j", None) not in f
    assert ("stop_inner()", "after_inner()", None) in f
    assert ("stop_inner()", "done()", None) not in f


def test_labeled_break_targets_outer_breakable_branch():
    inner = Loop("for i", at(3), "True", "False", (Break(at(4), target="sw"),), ())
    switch = Branch(
        "switch x",
        at(2),
        (Arm("case 1", (inner, Step("after_loop()", at(5)))),),
        "default",
        breakable=True,
        name="sw",
    )
    f = flow(chart((switch, Step("after_sw()", at(6)))))
    assert ("for i", "after_sw()", "True") in f
    assert ("for i", "after_loop()", "True") not in f


def test_stray_labeled_transfers_raise():
    loop = Loop("for i", at(2), "True", "False", (Break(at(3), target="missing"),), (), name="a")
    with pytest.raises(StrayLoopTransfer) as e:
        chart((loop,))
    assert (e.value.kind, e.value.loc) == ("break", at(3))

    switch = Branch(
        "switch x",
        at(2),
        (Arm("case 1", (Continue(at(3), target="sw"),)),),
        None,
        breakable=True,
        name="sw",
    )
    with pytest.raises(StrayLoopTransfer) as e:
        chart((switch,))
    assert (e.value.kind, e.value.loc) == ("continue", at(3))


def test_fallthrough_connects_to_next_arm_body():
    switch = Branch(
        "switch x",
        at(2),
        (
            Arm("case 1", (Step("a()", at(3)), Fallthrough(at(4)))),
            Arm("case 2", (Step("b()", at(5)), Fallthrough(at(6)))),
            Arm("default", (Step("c()", at(7)),)),
        ),
        None,
        breakable=True,
    )
    c = chart((switch, Step("after()", at(8))))
    assert_graph_integrity(c)
    f = flow(c)
    assert {
        ("switch x", "a()", "case 1"),
        ("a()", "b()", None),
        ("switch x", "b()", "case 2"),
        ("b()", "c()", None),
        ("switch x", "c()", "default"),
        ("c()", "after()", None),
    } <= f
    assert ("a()", "after()", None) not in f
    assert ("b()", "after()", None) not in f


def test_fallthrough_into_empty_arm_and_from_if_inside_arm():
    switch = Branch(
        "switch x",
        at(2),
        (
            Arm(
                "case 1",
                (
                    Branch(
                        "if cond",
                        at(3),
                        (Arm("True", (Step("a()", at(4)), Fallthrough(at(5)))),),
                        "False",
                    ),
                    Step("b()", at(6)),
                ),
            ),
            Arm("case 2", ()),
        ),
        None,
        breakable=True,
    )
    f = flow(chart((switch, Step("after()", at(7)))))
    assert {
        ("if cond", "a()", "True"),
        ("a()", "after()", None),
        ("if cond", "b()", "False"),
        ("b()", "after()", None),
        ("switch x", "after()", "case 2"),
    } <= f
    assert ("a()", "b()", None) not in f


def test_fallthrough_from_empty_arm():
    switch = Branch(
        "switch x",
        at(2),
        (
            Arm("case 1", (Fallthrough(at(3)),)),
            Arm("case 2", (Step("b()", at(4)),)),
        ),
        None,
        breakable=True,
    )
    f = flow(chart((switch,)))
    assert ("switch x", "b()", "case 1") in f
    assert ("switch x", "b()", "case 2") in f


def test_stray_fallthrough_raises():
    stray = (Fallthrough(at(2)),)
    with pytest.raises(StrayLoopTransfer) as e:
        chart(stray)
    assert (e.value.kind, e.value.loc) == ("fallthrough", at(2))

    # Last arm of a switch cannot fall through.
    last_arm = Branch(
        "switch x",
        at(2),
        (Arm("case 1", (Fallthrough(at(3)),)),),
        None,
        breakable=True,
    )
    with pytest.raises(StrayLoopTransfer) as e:
        chart((last_arm,))
    assert (e.value.kind, e.value.loc) == ("fallthrough", at(3))

    # Fallthrough inside a loop inside a switch arm is invalid.
    in_loop = Branch(
        "switch x",
        at(2),
        (
            Arm("case 1", (Loop("for c", at(3), "True", "False", (Fallthrough(at(4)),), ()),)),
            Arm("case 2", (Step("b()", at(5)),)),
        ),
        None,
        breakable=True,
    )
    with pytest.raises(StrayLoopTransfer) as e:
        chart((in_loop,))
    assert (e.value.kind, e.value.loc) == ("fallthrough", at(4))


def test_nested_switch_fallthrough_does_not_leak_to_outer():
    inner = Branch(
        "switch y",
        at(3),
        (Arm("case 1", (Fallthrough(at(4)),)),),
        None,
        breakable=True,
    )
    outer = Branch(
        "switch x",
        at(2),
        (Arm("case a", (inner,)), Arm("case b", (Step("b()", at(5)),))),
        None,
        breakable=True,
    )
    with pytest.raises(StrayLoopTransfer) as e:
        chart((outer,))
    assert (e.value.kind, e.value.loc) == ("fallthrough", at(4))


def test_shadowed_label_targets_innermost():
    inner = Loop(
        "for j",
        at(3),
        "True",
        "False",
        (Step("work()", at(4)), Break(at(5), target="same")),
        (),
        name="same",
    )
    outer = Loop(
        "for i",
        at(2),
        "True",
        "False",
        (inner, Step("after_inner()", at(6))),
        (),
        name="same",
    )
    c = chart((outer, Step("done()", at(7))))
    assert_graph_integrity(c)
    f = flow(c)
    assert ("work()", "after_inner()", None) in f
    assert ("work()", "done()", None) not in f


@pytest.mark.parametrize(
    ("transfer", "copy_label", "copy_id", "after_cleanup"),
    [
        (
            Break(at(5), target="outer"),
            "finally (break outer)",
            "f#L3C4~finally~break.outer@L3C4",
            "done()",
        ),
        (
            Continue(at(5), target="outer"),
            "finally (continue outer)",
            "f#L3C4~finally~continue.outer@L3C4",
            "for i",
        ),
    ],
)
def test_labeled_transfer_runs_intervening_finally(transfer, copy_label, copy_id, after_cleanup):
    inner = Loop("for j", at(4), "True", "False", (transfer,), ())
    outer = Loop(
        "for i",
        at(2),
        "True",
        "False",
        (try_finally(3, (inner,), (Step("cleanup()", at(6)),)),),
        (),
        name="outer",
    )
    c = chart((outer, Step("done()", at(7))))
    assert_graph_integrity(c)
    assert {
        ("for j", copy_label, "True"),
        (copy_label, "cleanup()", None),
        ("cleanup()", after_cleanup, None),
    } <= flow(c)
    assert copy_id in {n.id for n in c.nodes}


def test_break_inside_try_finally_in_breakable_branch():
    switch = Branch(
        "switch x",
        at(2),
        (
            Arm(
                "case 1",
                (try_finally(3, (Break(at(4)),), (Step("cleanup()", at(5)),)),),
            ),
        ),
        "default",
        breakable=True,
    )
    c = chart((switch, Step("after()", at(6))))
    assert_graph_integrity(c)
    f = flow(c)
    assert {
        ("try", "finally (break)", None),
        ("finally (break)", "cleanup()", None),
        ("cleanup()", "after()", None),
    } <= f


def test_fallthrough_runs_intervening_finally():
    switch = Branch(
        "switch x",
        at(2),
        (
            Arm(
                "case 1",
                (
                    try_finally(
                        3, (Step("a()", at(4)), Fallthrough(at(5))), (Step("cleanup()", at(6)),)
                    ),
                ),
            ),
            Arm("case 2", (Step("b()", at(7)),)),
        ),
        None,
        breakable=True,
    )
    c = chart((switch, Step("after()", at(8))))
    assert_graph_integrity(c)
    f = flow(c)
    assert {
        ("a()", "finally (fallthrough)", None),
        ("finally (fallthrough)", "cleanup()", None),
        ("cleanup()", "b()", None),
        ("b()", "after()", None),
    } <= f
    assert ("a()", "b()", None) not in f
    assert "f#L3C4~finally~fallthrough@L3C4" in {n.id for n in c.nodes}


def test_finally_break_overrides_fallthrough():
    switch = Branch(
        "switch x",
        at(2),
        (
            Arm("case 1", (try_finally(3, (Fallthrough(at(4)),), (Break(at(5)),)),)),
            Arm("case 2", (Step("b()", at(6)),)),
        ),
        None,
        breakable=True,
    )
    c = chart((switch, Step("after()", at(7))))
    assert_graph_integrity(c)
    f = flow(c)
    assert ("finally (fallthrough)", "after()", None) in f
    assert ("finally (fallthrough)", "b()", None) not in f


def test_fallthrough_inside_switch_inside_try_does_not_run_outer_finally():
    switch = Branch(
        "switch x",
        at(3),
        (
            Arm("case 1", (Step("a()", at(4)), Fallthrough(at(5)))),
            Arm("case 2", (Step("b()", at(6)),)),
        ),
        None,
        breakable=True,
    )
    c = chart((try_finally(2, (switch,), (Step("cleanup()", at(7)),)),))
    assert_graph_integrity(c)
    f = flow(c)
    assert ("a()", "b()", None) in f
    assert ("b()", "finally", None) in f
    assert "finally (fallthrough)" not in {n.label for n in c.nodes}


def test_stray_fallthrough_inside_try_reports_fallthrough_line():
    switch = Branch(
        "switch x",
        at(2),
        (Arm("case 1", (try_finally(3, (Fallthrough(at(4)),), (Step("cleanup()", at(5)),)),)),),
        None,
        breakable=True,
    )
    with pytest.raises(StrayLoopTransfer) as e:
        chart((switch,))
    assert (e.value.kind, e.value.loc) == ("fallthrough", at(4))
