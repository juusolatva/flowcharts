//! Dotted module names.

use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use crate::text::os_text;

/// A file's dotted module name (empty when it has none) and the package that relative imports
/// start from.
pub struct ModuleInfo {
    pub name: String,
    pub package: Vec<String>,
}

impl ModuleInfo {
    /// `pkg/io/load` → `pkg.io.load` in package `pkg.io`; `pkg/__init__` → `pkg` in package
    /// `pkg`; a bare `__init__` has no module name.
    pub fn from_key(key: &Path) -> Self {
        // NFC, not NFKC: macOS treats the encodings of one character (é, or e plus an accent)
        // as one file name, but Python does not normalize file names, so `ﬁ.py` is never `fi`.
        let mut parts: Vec<String> = key
            .iter()
            .map(|part| os_text(part).nfc().collect())
            .collect();
        let name = parts.join(".");
        let is_package = parts.pop().as_deref() == Some("__init__");
        Self {
            name: if is_package { parts.join(".") } else { name },
            package: parts,
        }
    }

    /// The package that `dots` leading dots mean, or `None` above the top.
    pub fn parent(&self, dots: usize) -> Option<&[String]> {
        let kept = (self.package.len() + 1).checked_sub(dots)?;
        (kept > 0).then(|| self.package.get(..kept)).flatten()
    }
}

/// A dotted name such as `a.b.c`, never empty.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dotted(String);

impl Dotted {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn join(&self, rest: &[String]) -> Self {
        let mut name = self.0.clone();
        for part in rest {
            name = name + "." + part;
        }
        Self(name)
    }

    /// How many parts it has.
    pub fn depth(&self) -> usize {
        self.0.matches('.').count() + 1
    }

    pub fn first(&self) -> Self {
        let first = self.0.split('.').next();
        Self::new(first.unwrap_or_default())
    }

    /// Every split in two, the longest first part first.
    pub fn splits(&self) -> impl Iterator<Item = (Self, &str)> {
        let dots = self.0.rmatch_indices('.');
        dots.map(|(i, _)| (Self::new(&self.0[..i]), &self.0[i + 1..]))
    }
}
