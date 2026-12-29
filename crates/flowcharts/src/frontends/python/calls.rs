//! Find the calls in Python code and the charts they may reach (static, best-effort).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use tree_sitter::Node;

use super::imports::{self, Binding};
use super::names::ModuleInfo;
use super::outline::{Class, Definition, Function, Outline, identifier};
use super::signature::parameter_name;
use crate::cfg::model::CallSite;
use crate::frontends::source::Source;
use crate::frontends::syntax::{child_of_kind, children, field, fields, named};
use crate::ir::CallRef;

/// A module's or function's bindings.
#[derive(Default)]
struct Scope {
    /// Name → what it defines; the first definition wins.
    definitions: HashMap<String, Target>,
    /// Name → bindings in source order.
    imports: HashMap<String, Vec<Binding>>,
    /// Bound to nothing we can resolve, but they stop the lookup.
    parameters: HashSet<String>,
}

impl Scope {
    fn binds(&self, name: &str) -> bool {
        self.definitions.contains_key(name)
            || self.imports.contains_key(name)
            || self.parameters.contains(name)
    }
}

struct Target {
    is_class: bool,
    qualname: String,
}

impl Target {
    fn function<'o>(function: &'o Function<'_>) -> (&'o str, Self) {
        let qualname = function.qualname.clone();
        let is_class = false;
        (&function.name, Self { is_class, qualname })
    }

    fn class(class: &Class) -> (&str, Self) {
        let qualname = class.qualname.clone();
        let is_class = true;
        (&class.name, Self { is_class, qualname })
    }

    /// The qualname that a call of `rest` (attribute parts, possibly none) on it reaches.
    fn reached_by(&self, rest: &[String]) -> Option<String> {
        let qualname = &self.qualname;
        match (self.is_class, rest) {
            (true, []) => Some(format!("{qualname}.__init__")),
            (true, _) => Some(format!("{qualname}.{}", rest.join("."))),
            (false, []) => Some(qualname.clone()),
            (false, _) => None,
        }
    }
}

/// Finds a file's call sites and their candidate targets.
pub struct Resolver<'t> {
    pub src: &'t Source,
    pub outline: &'t Outline<'t>,
    module_name: String,
    /// By function index; `None` is the module's scope.
    scopes: HashMap<Option<usize>, Scope>,
    /// Methods of each class: name → qualname, the first wins, so that `self.m` in a redefined
    /// class names that class's `m` (`C.m@L{line}`).
    methods: HashMap<(usize, &'t str), &'t str>,
}

impl<'t> Resolver<'t> {
    pub fn new(src: &'t Source, outline: &'t Outline<'t>, key: &Path) -> Self {
        let module = ModuleInfo::from_key(key);
        let mut scopes: HashMap<Option<usize>, Scope> = HashMap::new();
        for (index, function) in outline.functions.iter().enumerate() {
            scopes.entry(Some(index)).or_default().parameters = parameter_names(function.node, src);
        }
        for (scope, definition) in &outline.definitions {
            let (name, target) = match *definition {
                Definition::Function(id) => Target::function(&outline.functions[id]),
                Definition::Class(id) => Target::class(&outline.classes[id]),
            };
            let definitions = &mut scopes.entry(*scope).or_default().definitions;
            definitions.entry(name.to_owned()).or_insert(target);
        }
        let bindings = outline.imports.iter().flat_map(|import| {
            let bound = imports::bindings(import, &module, src).into_iter();
            bound.map(|(name, binding)| (import.scope, name, binding))
        });
        for (scope, name, binding) in bindings {
            let bound = &mut scopes.entry(scope).or_default().imports;
            bound.entry(name).or_default().extend(binding);
        }
        Self {
            src,
            outline,
            module_name: module.name,
            scopes,
            methods: methods(outline),
        }
    }

    pub fn into_module_name(self) -> String {
        self.module_name
    }

    /// The calls that the node of statement `stmt` owns, in pre-order. `scope` is the chart's
    /// function (`None` for the module chart).
    pub fn sites(&self, stmt: Node<'_>, scope: Option<usize>) -> Vec<CallSite> {
        call_roots(stmt)
            .into_iter()
            .flat_map(|root| self.outline.calls.within(root, scope))
            .filter_map(|call| field(call, "function"))
            .map(|callee| CallSite {
                text: self.src.label(callee),
                candidates: self.candidates(callee, scope),
            })
            .collect()
    }

    /// The innermost scope around `scope` that binds `name`.
    fn lookup(&self, name: &str, scope: Option<usize>) -> Option<&Scope> {
        let functions = &self.outline.functions;
        std::iter::successors(scope, |&id| functions[id].enclosing)
            .map(Some)
            .chain([None])
            .filter_map(|id| self.scopes.get(&id))
            .find(|scope| scope.binds(name))
    }

    fn own(&self, qualname: impl Into<String>) -> Option<CallRef> {
        (!self.module_name.is_empty()).then(|| CallRef::new(&self.module_name, qualname))
    }

    fn candidates(&self, callee: Node<'_>, scope: Option<usize>) -> Vec<CallRef> {
        let parts = name_parts(callee, self.src);
        let Some((first, rest)) = parts.split_first() else {
            return Vec::new();
        };
        if let ("self" | "cls", [method]) = (first.as_str(), rest)
            && let Some(class) = scope.and_then(|id| self.outline.functions[id].class)
        {
            return self.own_method(class, method).into_iter().collect();
        }
        let Some(table) = self.lookup(first, scope) else {
            return Vec::new();
        };
        let defined = table.definitions.get(first);
        let defined = defined.and_then(|target| target.reached_by(rest));
        let mut out: Vec<CallRef> = defined
            .and_then(|name| self.own(name))
            .into_iter()
            .collect();
        let bindings = table.imports.get(first).map_or(&[][..], Vec::as_slice);
        out.extend(imports::candidates(bindings, rest));
        let mut seen = HashSet::new();
        out.retain(|candidate| seen.insert(candidate.clone()));
        out
    }

    /// The target of `self.method()` in `class`, which may not define the method itself.
    fn own_method(&self, class: usize, method: &str) -> Option<CallRef> {
        match self.methods.get(&(class, method)) {
            Some(&qualname) => self.own(qualname),
            None => self.own(format!("{}.{method}", self.outline.classes[class].qualname)),
        }
    }
}

/// The qualname of the first definition of each method, by class and name.
fn methods<'t>(outline: &'t Outline<'t>) -> HashMap<(usize, &'t str), &'t str> {
    let mut methods = HashMap::new();
    for function in &outline.functions {
        if let Some(class) = function.class {
            let first = methods.entry((class, function.name.as_str()));
            first.or_insert(function.qualname.as_str());
        }
    }
    methods
}

/// The names a function's parameters bind.
fn parameter_names(function: Node<'_>, src: &Source) -> HashSet<String> {
    let parameters = field(function, "parameters").map(named);
    let names = parameters.unwrap_or_default().into_iter();
    names
        .map(|parameter| parameter_name(parameter, src))
        .filter(|name| !name.is_empty())
        .collect()
}

/// The subtrees whose calls the statement's node owns; the calls in nested statements belong
/// to the nodes of those.
fn call_roots(stmt: Node<'_>) -> Vec<Node<'_>> {
    let of_fields = |names: &[&str]| names.iter().filter_map(|n| field(stmt, n)).collect();
    match stmt.kind() {
        "if_statement" | "elif_clause" | "while_statement" => of_fields(&["condition"]),
        "match_statement" => {
            let mut roots = fields(stmt, "subject");
            let cases = field(stmt, "body").map(children).unwrap_or_default();
            roots.extend(cases.into_iter().filter_map(|case| field(case, "guard")));
            roots
        }
        "for_statement" => of_fields(&["left", "right"]),
        "with_statement" => child_of_kind(stmt, "with_clause").into_iter().collect(),
        "except_clause" | "except_group_clause" => {
            let mut roots = children(stmt);
            roots.retain(|child| child.kind() != "block");
            roots
        }
        "decorated_definition" => {
            let mut roots = children(stmt);
            roots.retain(|child| child.kind() == "decorator");
            // The definition is a `def` or `class`, so this recursion ends there.
            roots.extend(
                field(stmt, "definition")
                    .map(call_roots)
                    .unwrap_or_default(),
            );
            roots
        }
        "function_definition" => of_fields(&["type_parameters", "parameters", "return_type"]),
        "try_statement" => Vec::new(),
        _ => vec![stmt],
    }
}

/// `a.b.c` as `["a", "b", "c"]`; nothing unless it is a chain of plain names.
fn name_parts(callee: Node<'_>, src: &Source) -> Vec<String> {
    let mut parts = Vec::new();
    let mut node = callee;
    while node.kind() == "attribute" {
        let (Some(object), Some(attribute)) = (field(node, "object"), field(node, "attribute"))
        else {
            return Vec::new();
        };
        parts.push(identifier(attribute, src).into_owned());
        node = object;
    }
    if node.kind() != "identifier" {
        return Vec::new();
    }
    parts.push(identifier(node, src).into_owned());
    parts.reverse();
    parts
}
