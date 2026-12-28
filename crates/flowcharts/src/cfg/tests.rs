//! Builder tests for what no single language reaches, such as labeled transfers through
//! `finally`, and for the limits. `tests/cases` covers the rest from source code.

use std::collections::BTreeSet;

use super::builder::{ChartError, MAX_NODES, build_chart};
use super::model::{Arm, Block, Branch, CallSite, Handler, Head, Loop, Step, Stmt, Transfer, Try};
use crate::ir::{Chart, ChartOptions, SourceLocation};

fn at(line: usize) -> SourceLocation {
    SourceLocation {
        line,
        column: 4,
        end_line: line,
        end_column: 5,
    }
}

fn head(line: usize, label: &str) -> Head {
    Head::new(label, at(line), Vec::new())
}

fn step(line: usize, label: &str) -> Stmt {
    Stmt::Step(Step {
        head: head(line, label),
        body: vec![],
        hidden: false,
    })
}

fn hidden(line: usize, label: &str) -> Stmt {
    Stmt::Step(Step {
        head: head(line, label),
        body: vec![],
        hidden: true,
    })
}

fn transfer(line: usize, target: Option<&str>) -> Transfer {
    Transfer {
        loc: at(line),
        target: target.map(Into::into),
    }
}

fn break_(line: usize, target: Option<&str>) -> Stmt {
    Stmt::Break(transfer(line, target))
}

fn continue_(line: usize, target: Option<&str>) -> Stmt {
    Stmt::Continue(transfer(line, target))
}

fn arms(arms: impl IntoIterator<Item = (&'static str, Block)>) -> Vec<Arm> {
    arms.into_iter()
        .map(|(label, body)| Arm {
            edge_label: label.into(),
            body,
        })
        .collect()
}

fn if_(line: usize, label: &str, then: Block) -> Stmt {
    Stmt::Branch(Branch {
        head: head(line, label),
        arms: arms([("True", then)]),
        default: Some("False"),
        breakable: false,
        name: None,
    })
}

fn switch(
    line: usize,
    name: Option<&str>,
    cases: impl IntoIterator<Item = (&'static str, Block)>,
) -> Stmt {
    Stmt::Branch(Branch {
        head: head(line, "switch"),
        arms: arms(cases),
        default: None,
        breakable: true,
        name: name.map(Into::into),
    })
}

fn loop_(line: usize, name: &str, body: Block) -> Stmt {
    Stmt::Loop(Loop {
        head: head(line, &format!("for {name}")),
        enter: "True",
        exit: Some("False"),
        body,
        orelse: vec![],
        name: Some(name.into()),
    })
}

fn try_(line: usize, body: Block, handlers: Vec<Handler>, finalbody: Option<Block>) -> Stmt {
    Stmt::Try(Try {
        loc: at(line),
        body,
        handlers,
        orelse: vec![],
        finalbody,
    })
}

fn cleanup(line: usize, body: Block) -> Stmt {
    try_(line, body, vec![], Some(vec![step(90, "cleanup()")]))
}

fn build(body: &Block) -> Result<Chart, ChartError> {
    build_chart("f", &head(1, "f()"), body, &ChartOptions::default())
}

/// The chart's edges as `source -> target [label]`, by node label.
fn flow(body: Block) -> BTreeSet<String> {
    let graph = build(&body).unwrap();
    let label = |id: &str| &graph.nodes.iter().find(|n| n.id == id).unwrap().label;
    graph
        .edges
        .iter()
        .map(|e| {
            let note = e.label.as_ref().map(|l| format!(" [{l}]"));
            let (source, target) = (label(&e.source), label(&e.target));
            format!("{source} -> {target}{}", note.unwrap_or_default())
        })
        .collect()
}

#[track_caller]
fn assert_flow(flow: &BTreeSet<String>, present: &[&str], absent: &[&str]) {
    for edge in present {
        assert!(flow.contains(*edge), "missing {edge:?} in {flow:#?}");
    }
    for edge in absent {
        assert!(!flow.contains(*edge), "unexpected {edge:?} in {flow:#?}");
    }
}

#[track_caller]
fn assert_stray(body: Block, kind: &'static str, line: usize) {
    let loc = at(line);
    assert_eq!(build(&body), Err(ChartError::StrayTransfer { kind, loc }));
}

#[test]
fn hidden_steps_show_only_in_blocks_with_nothing_else() {
    let body = vec![
        if_(2, "if a", vec![hidden(3, "n = 0")]),
        if_(4, "if b", vec![hidden(5, "n = 1"), step(6, "g()")]),
    ];
    let flow = flow(body);
    assert_flow(&flow, &["if a -> n = 0 [True]", "if b -> g() [True]"], &[]);
}

#[test]
fn labeled_transfers_cross_loops_and_switches() {
    let cases = [
        ("1", vec![step(5, "stop()"), break_(6, Some("i"))]),
        ("2", vec![step(7, "next()"), continue_(8, Some("i"))]),
        ("3", vec![step(9, "inner()"), break_(10, Some("j"))]),
        ("4", vec![step(11, "leave()"), break_(12, None)]),
    ];
    let inner = loop_(
        3,
        "j",
        vec![switch(4, None, cases), step(13, "after_switch()")],
    );
    let outer = loop_(2, "i", vec![inner, step(14, "after_inner()")]);
    assert_flow(
        &flow(vec![outer, step(15, "done()")]),
        &[
            "stop() -> done()",
            "next() -> for i",
            "inner() -> after_inner()",
            "leave() -> after_switch()",
        ],
        &["stop() -> after_inner()", "next() -> for j"],
    );
}

#[test]
fn a_reused_label_means_the_innermost_target() {
    let inner = loop_(3, "same", vec![step(4, "work()"), break_(5, Some("same"))]);
    let outer = loop_(2, "same", vec![inner, step(6, "after_inner()")]);
    assert_flow(
        &flow(vec![outer, step(7, "done()")]),
        &["work() -> after_inner()"],
        &["work() -> done()"],
    );
}

#[test]
fn a_labeled_break_leaves_an_outer_switch() {
    let inner = loop_(3, "i", vec![break_(4, Some("sw"))]);
    let body = switch(2, Some("sw"), [("1", vec![inner, step(5, "after_loop()")])]);
    assert_flow(
        &flow(vec![body, step(6, "after()")]),
        &["for i -> after() [True]"],
        &["for i -> after_loop() [True]"],
    );
}

#[test]
fn labeled_transfers_run_the_finally_bodies_they_leave() {
    for (stmt, copy, id, after) in [
        (break_(5, Some("i")), "break i", "break.i", "done()"),
        (continue_(5, Some("i")), "continue i", "continue.i", "for i"),
    ] {
        let body = vec![
            loop_(2, "i", vec![cleanup(3, vec![loop_(4, "j", vec![stmt])])]),
            step(7, "done()"),
        ];
        let id = format!("f#L3C4~finally~{id}@L3C4");
        assert!(build(&body).unwrap().nodes.iter().any(|n| n.id == id));
        assert_flow(
            &flow(body),
            &[
                &format!("for j -> finally ({copy}) [True]"),
                &format!("finally ({copy}) -> cleanup()"),
                &format!("cleanup() -> {after}"),
            ],
            &[],
        );
    }
}

#[test]
fn break_in_a_switch_arm_runs_its_finally() {
    let body = switch(2, None, [("1", vec![cleanup(3, vec![break_(4, None)])])]);
    assert_flow(
        &flow(vec![body, step(6, "after()")]),
        &["try -> finally (break)", "cleanup() -> after()"],
        &[],
    );
}

#[test]
fn fallthrough_enters_the_next_arm() {
    let first = vec![
        if_(3, "if c", vec![Stmt::Fallthrough(at(4))]),
        step(5, "a()"),
    ];
    let cases = [("1", first), ("2", vec![step(6, "b()")])];
    assert_flow(
        &flow(vec![switch(2, None, cases), step(7, "after()")]),
        &["if c -> b() [True]", "switch -> b() [2]", "a() -> after()"],
        &["a() -> b()"],
    );
}

#[test]
fn fallthrough_runs_the_finally_it_leaves() {
    let first = cleanup(3, vec![step(4, "a()"), Stmt::Fallthrough(at(5))]);
    let cases = [("1", vec![first]), ("2", vec![step(7, "b()")])];
    assert_flow(
        &flow(vec![switch(2, None, cases), step(8, "after()")]),
        &[
            "a() -> finally (fallthrough)",
            "cleanup() -> b()",
            "b() -> after()",
        ],
        &["a() -> b()"],
    );
    // A switch inside the `try` stays inside it.
    let cases = [
        ("1", vec![step(4, "a()"), Stmt::Fallthrough(at(5))]),
        ("2", vec![step(6, "b()")]),
    ];
    assert_flow(
        &flow(vec![cleanup(2, vec![switch(3, None, cases)])]),
        &["a() -> b()", "b() -> finally"],
        &["a() -> finally (fallthrough)"],
    );
}

#[test]
fn a_finally_body_that_leaves_overrides_the_transfer() {
    let first = try_(
        3,
        vec![Stmt::Fallthrough(at(4))],
        vec![],
        Some(vec![break_(5, None)]),
    );
    let cases = [("1", vec![first]), ("2", vec![step(6, "b()")])];
    assert_flow(
        &flow(vec![switch(2, None, cases), step(7, "after()")]),
        &["finally (fallthrough) -> after()"],
        &["finally (fallthrough) -> b()"],
    );
}

#[test]
fn transfers_with_nowhere_to_go_are_errors() {
    assert_stray(vec![break_(2, None)], "break", 2);
    assert_stray(vec![cleanup(2, vec![break_(3, None)])], "break", 3);
    assert_stray(vec![loop_(2, "i", vec![break_(3, Some("x"))])], "break", 3);
    let in_switch = |stmt| vec![switch(2, Some("sw"), [("1", vec![stmt])])];
    assert_stray(in_switch(continue_(3, Some("sw"))), "continue", 3);
    assert_stray(vec![Stmt::Fallthrough(at(2))], "fallthrough", 2);
    // The last arm has no next one, and a loop or an inner switch is not the arm itself.
    let fallthrough = || Stmt::Fallthrough(at(4));
    assert_stray(in_switch(fallthrough()), "fallthrough", 4);
    for inner in [
        loop_(3, "i", vec![fallthrough()]),
        switch(3, None, [("a", vec![fallthrough()])]),
    ] {
        let cases = [("1", vec![inner]), ("2", vec![step(5, "b()")])];
        assert_stray(vec![switch(2, None, cases)], "fallthrough", 4);
    }
}

#[test]
fn an_exception_passes_through_finally_to_the_outer_handlers_once() {
    let handler = Handler {
        head: head(7, "except O"),
        body: vec![],
    };
    let inner = cleanup(3, vec![step(4, "a()")]);
    let graph = build(&vec![try_(2, vec![inner], vec![handler], None)]).unwrap();
    let from_copy = graph
        .edges
        .iter()
        .filter(|e| e.source == "f#L90C4~exception@L3C4");
    let targets: Vec<_> = from_copy.map(|e| e.target.as_str()).collect();
    assert_eq!(targets, ["f#L7C4"]);
}

#[test]
fn a_try_with_no_clauses_raises_into_the_enclosing_one() {
    // Not valid Python, but tree-sitter accepts it while code is being edited.
    let inner = try_(3, vec![Stmt::Raise(head(4, "raise"))], vec![], None);
    assert_flow(
        &flow(vec![cleanup(2, vec![inner])]),
        &["raise -> finally (exception) [exception]"],
        &[],
    );
    let alone = try_(2, vec![Stmt::Raise(head(3, "raise"))], vec![], None);
    assert_flow(&flow(vec![alone]), &["raise -> end"], &[]);
}

#[test]
fn every_finally_copy_records_its_calls() {
    let call = CallSite {
        text: "c".into(),
        candidates: vec![],
    };
    let finalbody = vec![Stmt::Step(Step {
        head: Head::new("c()", at(6), vec![call]),
        body: vec![],
        hidden: false,
    })];
    let leave = if_(4, "if x", vec![break_(5, None)]);
    let body = vec![loop_(
        2,
        "i",
        vec![try_(3, vec![leave], vec![], Some(finalbody))],
    )];
    let calls = build(&body).unwrap().calls;
    let nodes: BTreeSet<_> = calls.iter().map(|c| c.node.as_str()).collect();
    assert_eq!((calls.len(), nodes.len()), (3, 3)); // normal, break and exception
}

/// `try: if a(): return / f()  finally: <nested>`, `depth` levels deep: each level copies its
/// cleanup for the normal, return and exception paths.
fn nested_finally(depth: usize, line: usize) -> Block {
    if depth == 0 {
        return vec![step(line, "g()")];
    }
    let leave = if_(
        line + 1,
        "a()",
        vec![Stmt::Return(head(line + 2, "return"))],
    );
    let body = vec![leave, step(line + 3, "f()")];
    let finalbody = nested_finally(depth - 1, line + 5);
    vec![try_(line, body, vec![], Some(finalbody))]
}

#[test]
fn runaway_finally_copies_stop_at_the_node_limit() {
    let error = build(&nested_finally(12, 2)).unwrap_err();
    assert_eq!(error.to_string(), "more than 10000 nodes");
    assert!(build(&nested_finally(4, 2)).unwrap().nodes.len() < MAX_NODES);
}

#[test]
fn exception_edges_stop_at_the_edge_limit() {
    let handlers = |line: usize| -> Vec<Handler> {
        (line..line + 300)
            .map(|line| Handler {
                head: head(line, "except E"),
                body: vec![],
            })
            .collect()
    };
    let inner = try_(3, vec![step(4, "f()")], handlers(5), None);
    let error = build(&vec![try_(2, vec![inner], handlers(305), None)]).unwrap_err();
    assert_eq!(error.to_string(), "more than 40000 edges");
}
