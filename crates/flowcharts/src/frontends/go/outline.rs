//! The functions, imports, calls and syntax errors of a file.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use tree_sitter::{Node, Query};

use crate::frontends::source::Source;
use crate::frontends::syntax::{CallIndex, Item, field, line, named, outline};

static QUERY: LazyLock<Query> = LazyLock::new(|| {
    Query::new(
        &tree_sitter_go::LANGUAGE.into(),
        include_str!("../../../queries/go.scm"),
    )
    .expect("queries/go.scm matches the grammar")
});

pub struct Function<'t> {
    pub node: Node<'t>,
    pub qualname: String,
    pub name: String,
    pub receiver: Receiver,
}

/// A method's receiver; both parts are empty for a function.
#[derive(Default)]
pub struct Receiver {
    pub type_name: String,
    /// Empty when it has no name that calls could use.
    pub name: String,
}

#[derive(Default)]
pub struct Outline<'t> {
    pub functions: Vec<Function<'t>>,
    pub package: String,
    /// `import_spec` nodes in source order.
    pub imports: Vec<Node<'t>>,
    /// Calls by function, without the ones in function literals.
    pub calls: CallIndex<'t>,
    /// The first syntax error in each function, and outside every function.
    errors: HashMap<Option<usize>, usize>,
    qualnames: HashSet<String>,
}

impl<'t> Outline<'t> {
    pub fn new(src: &'t Source) -> Self {
        let items = outline(&src.tree, &QUERY, &src.text);
        let mut out = Self::default();
        // The function each container item belongs to; literals belong to the one around them.
        let mut owners: HashMap<usize, usize> = HashMap::new();
        for (index, item) in items.iter().enumerate() {
            let owner = item.parent.and_then(|i| owners.get(&i).copied());
            let owned = match item.kind {
                "function" if owner.is_none() => out.add_function(item.node, src),
                "closure" => owner,
                "call" => {
                    let in_closure = item.parent.is_some_and(|i| items[i].kind == "closure");
                    out.add_call(owner.filter(|_| !in_closure), item.node);
                    None
                }
                _ => {
                    out.add_other(item, owner, src);
                    None
                }
            };
            owners.extend(owned.map(|function| (index, function)));
        }
        let root = src.tree.root_node();
        if root.is_error() {
            out.errors.entry(None).or_insert_with(|| line(root));
        }
        out
    }

    fn add_call(&mut self, function: Option<usize>, call: Node<'t>) {
        if function.is_some() {
            self.calls.add(function, call);
        }
    }

    fn add_other(&mut self, item: &Item<'t>, owner: Option<usize>, src: &Source) {
        match item.kind {
            "import" => self.imports.push(item.node),
            "package" if self.package.is_empty() => {
                self.package = src.raw(item.node).to_owned();
            }
            // The whole file can be one error; a more precise one inside it wins.
            "error" if item.node.parent().is_some() => {
                let first = self.errors.entry(owner);
                first.or_insert_with(|| line(item.node));
            }
            _ => {}
        }
    }

    /// Add a declaration that gets a chart or a warning; its index.
    fn add_function(&mut self, node: Node<'t>, src: &Source) -> Option<usize> {
        // Valid extern/assembly declarations have no body and no parse error.
        if field(node, "body").is_none() && !node.has_error() {
            return None;
        }
        let name = src.raw(field(node, "name")?).to_owned();
        if name.is_empty() {
            return None;
        }
        let receiver = receiver(node, src);
        let qualname = match receiver.type_name.as_str() {
            "" => name.clone(),
            type_name => format!("{type_name}.{name}"),
        };
        let qualname = self.unique(qualname, node);
        self.functions.push(Function {
            node,
            qualname,
            name,
            receiver,
        });
        Some(self.functions.len() - 1)
    }

    /// `qualname`, with the line (and the column if needed) when it is taken.
    fn unique(&mut self, qualname: String, node: Node<'_>) -> String {
        let on_line = format!("{qualname}@L{}", line(node));
        let at_column = format!("{on_line}C{}", node.start_position().column);
        let taken = |name: &String| self.qualnames.contains(name);
        let free = [qualname, on_line].into_iter().find(|name| !taken(name));
        let name = free.unwrap_or(at_column);
        self.qualnames.insert(name.clone());
        name
    }

    /// Line of the first syntax error in a function, or outside every function.
    pub fn error_line(&self, function: Option<usize>) -> Option<usize> {
        self.errors.get(&function).copied()
    }
}

fn receiver(method: Node<'_>, src: &Source) -> Receiver {
    let parameter = field(method, "receiver")
        .map(named)
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.kind() == "parameter_declaration");
    let Some(parameter) = parameter else {
        return Receiver::default();
    };
    let name = field(parameter, "name").map_or("", |name| src.raw(name));
    Receiver {
        type_name: field(parameter, "type")
            .and_then(base_type)
            .map(|node| src.raw(node).to_owned())
            .unwrap_or_default(),
        name: if name == "_" { "" } else { name }.to_owned(),
    }
}

/// Unwrap pointers, parentheses and generic arguments down to the receiver type's name.
fn base_type(mut node: Node<'_>) -> Option<Node<'_>> {
    loop {
        node = match node.kind() {
            "type_identifier" | "identifier" => return Some(node),
            "generic_type" => field(node, "type")?,
            "pointer_type" | "parenthesized_type" | "type_elem" => *named(node).first()?,
            _ => return None,
        };
    }
}
