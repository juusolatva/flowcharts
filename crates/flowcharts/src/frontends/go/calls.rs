//! Find Go calls and the charts they may reach (static, best-effort).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use tree_sitter::Node;
use unicode_normalization::UnicodeNormalization;

use super::imports;
use super::nodes::Shadowed;
use super::outline::Outline;
use super::signature::signature_names;
use crate::cfg::model::CallSite;
use crate::frontends::source::Source;
use crate::frontends::syntax::{field, named, only};
use crate::ir::CallRef;
use crate::text::os_text;

/// Finds a file's call sites and their candidate targets.
pub struct Resolver<'t> {
    pub src: &'t Source,
    pub outline: &'t Outline<'t>,
    /// Built-in names that the package's declarations in this file redeclare.
    pub package_shadows: Shadowed,
    module_name: String,
    /// Local name → imported paths, in source order.
    imports: HashMap<String, Vec<String>>,
    /// By function: the names its signature takes from the package and the imports.
    signatures: Vec<HashSet<&'t str>>,
}

impl<'t> Resolver<'t> {
    pub fn new(src: &'t Source, outline: &'t Outline<'t>, key: &Path) -> Self {
        let mut imports: HashMap<String, Vec<String>> = HashMap::new();
        for spec in &outline.imports {
            if let Some((alias, path)) = imports::alias_and_path(*spec, src) {
                let paths = imports.entry(alias).or_default();
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        let functions = outline.functions.iter();
        Self {
            src,
            outline,
            package_shadows: Shadowed::by_declarations_in(src.tree.root_node(), src),
            module_name: package_module_name(&outline.package, key),
            imports,
            signatures: functions.map(|f| signature_names(f.node, src)).collect(),
        }
    }

    pub fn into_module_name(self) -> String {
        self.module_name
    }

    /// The calls that the node of statement `stmt` owns, in pre-order, without the ones in
    /// function literals.
    pub fn sites(&self, stmt: Node<'_>, function: usize) -> Vec<CallSite> {
        call_roots(stmt)
            .into_iter()
            .flat_map(|root| self.outline.calls.within(root, Some(function)))
            .filter_map(callee)
            .map(|callee| CallSite {
                text: self.src.label(callee),
                candidates: self.candidates(callee, function),
            })
            .collect()
    }

    fn candidates(&self, callee: Node<'_>, function: usize) -> Vec<CallRef> {
        let parts = name_parts(callee, self.src);
        let Some((&first, rest)) = parts.split_first() else {
            return Vec::new();
        };
        if self.signatures[function].contains(first) {
            return Vec::new();
        }
        let own = |qualname: String| match self.module_name.as_str() {
            "" => Vec::new(),
            module => vec![CallRef::new(module, qualname)],
        };
        let receiver = &self.outline.functions[function].receiver;
        match rest {
            [method] if receiver.name == first => match receiver.type_name.as_str() {
                "" => Vec::new(),
                type_name => own(format!("{type_name}.{method}")),
            },
            _ if receiver.name == first => Vec::new(),
            [] => own(first.to_owned()),
            [name] => self
                .imports
                .get(first)
                .map(|paths| imports::candidates(paths, name))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }
}

/// Derive a file's module name from its output key and `package` clause. Files at the scan root
/// use `./<package>`, so they never merge with a child directory of the same name; the others
/// share their parent directory, with an external `_test` package named after it.
fn package_module_name(package: &str, key: &Path) -> String {
    let package: String = package.nfc().collect();
    let mut parts: Vec<String> = key
        .iter()
        .map(|part| os_text(part).nfc().collect())
        .collect();
    let file = parts.pop().unwrap_or_default();
    let Some(directory) = parts.last() else {
        return if package.is_empty() {
            file
        } else {
            format!("./{package}")
        };
    };
    let external_test = package.ends_with("_test") && package != *directory;
    let parent = parts.join("/");
    if external_test {
        format!("{parent} ({package})")
    } else {
        parent
    }
}

/// The subtrees whose calls the statement's node owns; the calls in nested statements belong
/// to the nodes of those.
fn call_roots(stmt: Node<'_>) -> Vec<Node<'_>> {
    let of_cases = |kind: &str, name: &str| -> Vec<Node<'_>> {
        named(stmt)
            .into_iter()
            .filter(|child| child.kind() == kind)
            .filter_map(|case| field(case, name))
            .collect()
    };
    match stmt.kind() {
        "if_statement" => field(stmt, "condition").into_iter().collect(),
        "for_statement" => {
            let mut roots = named(stmt);
            roots.retain(|child| child.kind() != "block");
            roots
        }
        "expression_switch_statement" => {
            let mut roots: Vec<_> = field(stmt, "value").into_iter().collect();
            roots.extend(of_cases("expression_case", "value"));
            roots
        }
        "type_switch_statement" => field(stmt, "value").into_iter().collect(),
        "select_statement" => of_cases("communication_case", "communication"),
        _ => vec![stmt],
    }
}

/// What a call calls, without generic arguments; `None` for a function literal.
fn callee(call: Node<'_>) -> Option<Node<'_>> {
    let mut node = field(call, "function").or_else(|| field(call, "type"))?;
    loop {
        node = match node.kind() {
            "func_literal" => return None,
            "generic_type" => field(node, "type")?,
            "index_expression" => field(node, "operand")?,
            _ => return Some(node),
        };
    }
}

/// `pkg.Fn` as `["pkg", "Fn"]`; nothing unless it is a chain of plain names.
fn name_parts<'s>(callee: Node<'_>, src: &'s Source) -> Vec<&'s str> {
    let mut parts = Vec::new();
    let mut node = callee;
    loop {
        let (inner, name) = match node.kind() {
            "identifier" | "type_identifier" | "package_identifier" | "field_identifier" => {
                parts.push(src.raw(node));
                parts.reverse();
                return parts;
            }
            "parenthesized_expression" => (only(&named(node)), None),
            "selector_expression" => (field(node, "operand"), field(node, "field")),
            "qualified_type" => (field(node, "package"), field(node, "name")),
            _ => return Vec::new(),
        };
        let Some(inner) = inner else {
            return Vec::new();
        };
        parts.extend(name.map(|name| src.raw(name)));
        node = inner;
    }
}
