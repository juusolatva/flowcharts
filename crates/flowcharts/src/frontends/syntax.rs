//! Tree-sitter helpers shared by the frontends: child access and the query-driven outline.

use std::collections::HashMap;

use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

pub fn children(node: Node<'_>) -> Vec<Node<'_>> {
    node.children(&mut node.walk()).collect()
}

/// Named children without the grammar's extras (comments, line continuations), which can
/// appear anywhere, including before a statement's expression.
pub fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut out: Vec<_> = node.named_children(&mut node.walk()).collect();
    out.retain(|child| !is_extra(*child));
    out
}

pub fn is_extra(node: Node<'_>) -> bool {
    matches!(node.kind(), "comment" | "line_continuation")
}

/// The only element of `nodes`, if there is exactly one.
pub fn only<'t>(nodes: &[Node<'t>]) -> Option<Node<'t>> {
    match nodes {
        [node] => Some(*node),
        _ => None,
    }
}

pub fn field<'t>(node: Node<'t>, name: &str) -> Option<Node<'t>> {
    node.child_by_field_name(name)
}

pub fn fields<'t>(node: Node<'t>, name: &str) -> Vec<Node<'t>> {
    node.children_by_field_name(name, &mut node.walk())
        .collect()
}

pub fn child_of_kind<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    children(node).into_iter().find(|c| c.kind() == kind)
}

pub fn line(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

/// Something the language's query captured.
#[derive(Clone, Copy, Debug)]
pub struct Item<'t> {
    pub kind: &'static str,
    pub node: Node<'t>,
    /// Index of the innermost container (`function`, `class` or `closure`) around it.
    pub parent: Option<usize>,
}

/// Every capture of `query` in `tree`, in source order with outer nodes first. Each pattern
/// must capture one node.
pub fn outline<'t>(tree: &'t Tree, query: &'static Query, source: &str) -> Vec<Item<'t>> {
    let names = query.capture_names();
    let mut items: Vec<Item<'t>> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), source.as_bytes());
    while let Some(found) = matches.next() {
        for capture in found.captures() {
            let node = capture.node;
            while open.last().is_some_and(|&i| !contains(items[i].node, node)) {
                open.pop();
            }
            let kind = names[capture.index as usize];
            items.push(Item {
                kind,
                node,
                parent: open.last().copied(),
            });
            if matches!(kind, "function" | "class" | "closure") {
                open.push(items.len() - 1);
            }
        }
    }
    items
}

/// Whether `outer`, which comes before `node` in pre-order, is an ancestor of it.
fn contains(outer: Node<'_>, node: Node<'_>) -> bool {
    if node.start_byte() < outer.end_byte() {
        return true;
    }
    // An empty node (a missing token) where `outer` ends may be inside it or after it.
    node.start_byte() == outer.end_byte()
        && node.start_byte() == node.end_byte()
        && std::iter::successors(node.parent(), |n| n.parent()).any(|n| n == outer)
}

/// Call nodes grouped by the function whose chart owns them, in source order.
#[derive(Default)]
pub struct CallIndex<'t> {
    by_owner: HashMap<Option<usize>, Vec<Node<'t>>>,
}

impl<'t> CallIndex<'t> {
    pub fn add(&mut self, owner: Option<usize>, call: Node<'t>) {
        self.by_owner.entry(owner).or_default().push(call);
    }

    /// The owner's calls written in `root`, outer calls before the ones in their arguments.
    pub fn within(&self, root: Node<'_>, owner: Option<usize>) -> impl Iterator<Item = Node<'t>> {
        let range = root.byte_range();
        let calls = self.by_owner.get(&owner).map_or(&[][..], Vec::as_slice);
        let first = calls.partition_point(|call| call.start_byte() < range.start);
        calls[first..]
            .iter()
            .copied()
            .take_while(move |call| call.start_byte() < range.end)
            .filter(move |call| call.end_byte() <= range.end)
    }
}
