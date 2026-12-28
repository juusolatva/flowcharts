//! The functions, classes, imports, calls and syntax errors of a file, with their nesting.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use tree_sitter::{Node, Query};
use unicode_normalization::{IsNormalized, UnicodeNormalization, is_nfkc_quick};

use crate::frontends::source::Source;
use crate::frontends::syntax::{CallIndex, Item, child_of_kind, field, line, outline};

static QUERY: LazyLock<Query> = LazyLock::new(|| {
    Query::new(
        &tree_sitter_python::LANGUAGE.into(),
        include_str!("../../../queries/python.scm"),
    )
    .expect("queries/python.scm matches the grammar")
});

pub struct Function<'t> {
    pub node: Node<'t>,
    pub qualname: String,
    pub name: String,
    pub is_async: bool,
    /// The nearest enclosing function, `None` for an outermost one.
    pub enclosing: Option<usize>,
    /// The class whose body the function is written in directly.
    pub class: Option<usize>,
}

pub struct Class {
    pub qualname: String,
    pub name: String,
    /// The nearest enclosing function; `None` for the module.
    pub enclosing: Option<usize>,
}

/// An `import` or `from … import` statement and the scope that it binds names in.
pub struct Import<'t> {
    pub node: Node<'t>,
    pub is_from: bool,
    pub scope: Option<usize>,
}

/// A name bound by `def` or `class` in the scope of a function (`None`: the module).
pub enum Definition {
    Function(usize),
    Class(usize),
}

/// Functions are referred to by their index in `functions`; `None` stands for the module.
#[derive(Default)]
pub struct Outline<'t> {
    pub functions: Vec<Function<'t>>,
    pub classes: Vec<Class>,
    /// In source order.
    pub definitions: Vec<(Option<usize>, Definition)>,
    pub imports: Vec<Import<'t>>,
    pub calls: CallIndex<'t>,
    /// The first syntax error in each function's own code, and outside every function.
    errors: HashMap<Option<usize>, usize>,
    qualnames: HashSet<String>,
}

/// What a container item (a function or a class) became.
#[derive(Clone, Copy)]
enum Container {
    Function(usize),
    Class(usize),
}

impl<'t> Outline<'t> {
    pub fn new(src: &'t Source) -> Self {
        let items = outline(&src.tree, &QUERY, &src.text);
        let mut out = Self::default();
        let mut containers: HashMap<usize, Container> = HashMap::new();
        for (index, item) in items.iter().enumerate() {
            let parent = item.parent.and_then(|i| containers.get(&i).copied());
            let scope = out.function_of(parent);
            match item.kind {
                "function" => {
                    let id = out.add_function(item, parent, src);
                    containers.insert(index, Container::Function(id));
                }
                "class" => {
                    let id = out.add_class(item, parent, src);
                    containers.insert(index, Container::Class(id));
                }
                "call" => {
                    let owner = out.body_owner(item.node, scope);
                    out.calls.add(owner, item.node);
                }
                "error" => {
                    // The whole file can be one error; a more precise one inside it wins.
                    if item.node.parent().is_some() {
                        out.errors.entry(scope).or_insert_with(|| line(item.node));
                    }
                }
                // A class body binds nothing visible to the functions inside it.
                kind if !matches!(parent, Some(Container::Class(_))) => out.imports.push(Import {
                    node: item.node,
                    is_from: kind == "import.from",
                    scope,
                }),
                _ => {}
            }
        }
        let root = src.tree.root_node();
        if root.is_error() {
            out.errors.entry(None).or_insert_with(|| line(root));
        }
        out
    }

    /// Line of the first syntax error in a function's own code (nested functions excluded), or
    /// in the code outside every function.
    pub fn error_line(&self, function: Option<usize>) -> Option<usize> {
        self.errors.get(&function).copied()
    }

    fn function_of(&self, container: Option<Container>) -> Option<usize> {
        match container? {
            Container::Function(id) => Some(id),
            Container::Class(id) => self.classes[id].enclosing,
        }
    }

    /// The function whose body `node` is in, starting from the innermost function around it:
    /// parameter defaults and annotations run in the enclosing scope.
    fn body_owner(&self, node: Node<'_>, innermost: Option<usize>) -> Option<usize> {
        std::iter::successors(innermost, |&id| self.functions[id].enclosing).find(|&id| {
            field(self.functions[id].node, "body")
                .is_some_and(|body| body.start_byte() <= node.start_byte())
        })
    }

    fn prefix(&self, container: Option<Container>) -> String {
        match container {
            Some(Container::Function(id)) => format!("{}.", self.functions[id].qualname),
            Some(Container::Class(id)) => format!("{}.", self.classes[id].qualname),
            None => String::new(),
        }
    }

    fn add_function(&mut self, item: &Item<'t>, parent: Option<Container>, src: &Source) -> usize {
        let name = name_of(item.node, src);
        let mut qualname = self.prefix(parent) + &name;
        if self.qualnames.contains(&qualname) {
            qualname = format!("{qualname}@L{}", line(item.node));
        }
        self.qualnames.insert(qualname.clone());
        let id = self.functions.len();
        let enclosing = self.function_of(parent);
        let class = match parent {
            Some(Container::Class(class)) => Some(class),
            _ => {
                self.definitions.push((enclosing, Definition::Function(id)));
                None
            }
        };
        self.functions.push(Function {
            node: item.node,
            qualname,
            name,
            is_async: child_of_kind(item.node, "async").is_some(),
            enclosing,
            class,
        });
        id
    }

    fn add_class(&mut self, item: &Item<'t>, parent: Option<Container>, src: &Source) -> usize {
        let id = self.classes.len();
        let enclosing = self.function_of(parent);
        let name = name_of(item.node, src);
        self.classes.push(Class {
            qualname: self.prefix(parent) + &name,
            name,
            enclosing,
        });
        if !matches!(parent, Some(Container::Class(_))) {
            self.definitions.push((enclosing, Definition::Class(id)));
        }
        id
    }
}

/// A name or dotted name as Python reads it: NFKC-normalized (PEP 3131), so different spellings
/// of one name (`é` precomposed or as `e` plus an accent) are equal.
pub fn identifier<'s>(node: Node<'_>, src: &'s Source) -> Cow<'s, str> {
    let text = src.raw(node);
    match is_nfkc_quick(text.chars()) {
        IsNormalized::Yes => Cow::Borrowed(text),
        _ => Cow::Owned(text.nfkc().collect()),
    }
}

fn name_of(definition: Node<'_>, src: &Source) -> String {
    field(definition, "name")
        .map(|name| identifier(name, src).into_owned())
        .unwrap_or_default()
}
