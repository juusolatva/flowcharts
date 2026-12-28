//! Whether a `match` statement's last case always matches (then there is no "no match" exit).

use tree_sitter::Node;

use crate::frontends::syntax::{children, field, named, only};

/// An irrefutable pattern with no guard: `_`, a capture name, one in parentheses, `P as name`
/// with `P` irrefutable, or an or-pattern with an irrefutable alternative.
pub fn irrefutable(case: Node<'_>) -> bool {
    let is_pattern = |n: &Node<'_>| n.kind() == "case_pattern";
    let patterns: Vec<_> = named(case).into_iter().filter(is_pattern).collect();
    // `case y,:` is a one-element sequence pattern.
    if field(case, "guard").is_some() || has_comma(case) {
        return false;
    }
    let Some(pattern) = only(&patterns) else {
        return false;
    };
    // The pattern matches when any of these does: alternatives add more, the rest unwrap.
    let mut open = vec![pattern];
    while let Some(pattern) = open.pop() {
        let inner = named(pattern).into_iter().find(is_pattern);
        match pattern.kind() {
            "_" => return true,
            "dotted_name" if pattern.named_child_count() == 1 => return true,
            "case_pattern" => open.extend(only(&children(pattern))),
            "tuple_pattern" if !has_comma(pattern) => open.extend(inner),
            "as_pattern" => open.extend(inner),
            "union_pattern" => open.extend(children(pattern)),
            _ => {}
        }
    }
    false
}

fn has_comma(node: Node<'_>) -> bool {
    children(node).iter().any(|c| c.kind() == ",")
}
