//! Import bindings in a scope, and the call targets a call through them may reach.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};

use tree_sitter::Node;

use super::names::{Dotted, ModuleInfo};
use super::nodes::always_runs;
use super::outline::{Import, identifier};
use crate::frontends::source::Source;
use crate::frontends::syntax::{child_of_kind, field, fields};
use crate::frontends::{MAX_CANDIDATES, is_overlong};
use crate::ir::CallRef;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    From(FromImport),
    Module(ModuleImport),
}

/// `from module import name`: `name` may be a submodule or a name in `module`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FromImport {
    module: Dotted,
    name: Dotted,
}

/// `import x.y` (`base` `x`, reachable `x` and `x.y`) or `import x.y as z` (`base` and
/// reachable `x.y` only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleImport {
    base: Dotted,
    reachable: BTreeSet<Dotted>,
    /// The import always runs: it sits directly in a module's or function's body, not in a
    /// `try`, `if` or other block.
    certain: bool,
}

/// An imported name and what it is imported `as`.
struct Imported {
    name: Dotted,
    alias: Option<String>,
}

/// A name that an import binds. Without a binding the import is too long to resolve, but it
/// still hides the name in outer scopes.
type Bound = (String, Option<Binding>);

/// The names an import statement in `module` binds.
pub fn bindings(import: &Import<'_>, module: &ModuleInfo, src: &Source) -> Vec<Bound> {
    let imported = fields(import.node, "name")
        .into_iter()
        .map(|node| Imported::read(node, src));
    if !import.is_from {
        let certain = always_runs(import.node, src);
        return imported.map(|name| name.bound_module(certain)).collect();
    }
    let source = field(import.node, "module_name");
    match source.and_then(|source| from_module(source, module, src)) {
        Some(from) => imported.map(|name| name.bound_from(&from)).collect(),
        None => Vec::new(),
    }
}

impl Imported {
    fn read(node: Node<'_>, src: &Source) -> Self {
        let text = |node| identifier(node, src).into_owned();
        let name = field(node, "name").unwrap_or(node);
        Self {
            name: Dotted::new(text(name)),
            alias: field(node, "alias").map(text),
        }
    }

    fn bound_from(self, module: &Dotted) -> Bound {
        let bound = self.alias.unwrap_or_else(|| self.name.as_str().to_owned());
        if is_overlong(&format!("{}.{}", module.as_str(), self.name.as_str())) {
            return (bound, None);
        }
        let import = FromImport {
            module: module.clone(),
            name: self.name,
        };
        (bound, Some(Binding::From(import)))
    }

    fn bound_module(self, certain: bool) -> Bound {
        if is_overlong(self.name.as_str()) {
            let first = || self.name.first().as_str().to_owned();
            return (self.alias.unwrap_or_else(first), None);
        }
        let mut reachable = BTreeSet::from([self.name.clone()]);
        let (bound, base) = match self.alias {
            Some(alias) => (alias, self.name),
            None => {
                reachable.extend(self.name.splits().map(|(module, _)| module));
                let first = self.name.first();
                (first.as_str().to_owned(), first)
            }
        };
        let import = ModuleImport {
            base,
            reachable,
            certain,
        };
        (bound, Some(Binding::Module(import)))
    }
}

/// The absolute module of `from SOURCE import …`, or `None` above the top.
fn from_module(source: Node<'_>, module: &ModuleInfo, src: &Source) -> Option<Dotted> {
    let text = |node| identifier(node, src).into_owned();
    if source.kind() != "relative_import" {
        return Some(Dotted::new(text(source)));
    }
    let dots = child_of_kind(source, "import_prefix").map_or(1, |prefix| {
        src.raw(prefix).bytes().filter(|b| *b == b'.').count()
    });
    let mut parts = module.parent(dots)?.to_vec();
    parts.extend(child_of_kind(source, "dotted_name").map(text));
    Some(Dotted::new(parts.join(".")))
}

/// Candidates through the imports binding one name, in source order. Each import counts on its
/// own (it may sit in one branch of a `try` or `if`), but the `import` bindings of one package
/// come together, the longest module first: with `import a.b` and `import a.c`, `a.c.f()` must
/// try `a.c` before `a`. Only the first [`MAX_CANDIDATES`] different ones are kept, and an overlong `rest`
/// gives none.
pub fn candidates(bindings: &[Binding], rest: &[String]) -> Vec<CallRef> {
    if is_overlong(&rest.join(".")) {
        return Vec::new();
    }
    let modules = bindings.iter().filter_map(|binding| match binding {
        Binding::Module(import) => Some(import),
        Binding::From(_) => None,
    });
    let modules: Vec<_> = modules.collect();
    let mut done: BTreeSet<&Dotted> = BTreeSet::new();
    let found = bindings.iter().flat_map(|binding| match binding {
        Binding::From(import) => import.candidates(rest),
        Binding::Module(import) if done.insert(&import.base) => {
            let mut package = modules.clone();
            package.retain(|other| other.base == import.base);
            package_candidates(&package, &import.base.join(rest))
        }
        Binding::Module(_) => Vec::new(),
    });
    let mut seen = HashSet::new();
    let different = found.filter(|candidate| seen.insert(candidate.clone()));
    different.take(MAX_CANDIDATES).collect()
}

impl FromImport {
    /// Candidates for calling `rest` (attribute parts, possibly none) on the name.
    fn candidates(&self, rest: &[String]) -> Vec<CallRef> {
        let Self { module, name } = self;
        let chain = name.join(rest);
        let attribute = CallRef::new(module.as_str(), chain.as_str());
        if rest.is_empty() {
            let constructor = format!("{}.__init__", name.as_str());
            return vec![attribute, CallRef::new(module.as_str(), constructor)];
        }
        // `name` may be a module or a package with submodules below it; every split, the
        // longest module first, then `name` as an attribute of `module`.
        let submodules = chain.splits().map(|(submodule, called)| {
            CallRef::new(
                format!("{}.{}", module.as_str(), submodule.as_str()),
                called,
            )
        });
        submodules.chain([attribute]).collect()
    }
}

/// Candidates for calling `chain` through the `import` bindings of one package, the longest
/// module first. A module reachable through an import that always runs is certainly a module, so
/// shorter fallbacks through it are dropped (none at all when the whole chain is a module).
fn package_candidates(modules: &[&ModuleImport], chain: &Dotted) -> Vec<CallRef> {
    let is_certain = |name: &Dotted| {
        modules
            .iter()
            .any(|module| module.certain && module.reachable.contains(name))
    };
    if is_certain(chain) {
        return Vec::new(); // modules are not called
    }
    let known = chain.splits().find(|(module, _)| is_certain(module));
    let known = known.map_or(0, |(module, _)| module.depth());
    let mut found: Vec<_> = modules
        .iter()
        .filter(|module| !module.reachable.contains(chain))
        .filter_map(|module| {
            chain
                .splits()
                .find(|(name, _)| module.reachable.contains(name))
        })
        .filter(|(module, _)| module.depth() >= known)
        .collect();
    found.sort_by_key(|(module, _)| Reverse(module.depth()));
    let refs = found.into_iter();
    refs.map(|(module, called)| CallRef::new(module.as_str(), called))
        .collect()
}
