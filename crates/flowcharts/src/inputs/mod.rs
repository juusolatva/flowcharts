//! Turn `PATH` arguments into the files to chart and the output key of each.
//!
//! A file argument is charted as given. A directory argument is walked recursively; the files
//! found get output keys relative to it, so the output tree mirrors the source tree.

mod collisions;
mod glob;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

pub use collisions::{Reserved, case_key, collision_error};

use crate::frontends::frontend_for_path;
use crate::text::{os_text, path_text};

const SKIPPED_DIRS: [&str; 2] = ["__pycache__", "vendor"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub path: PathBuf,
    /// Output path relative to the output directory, without extension.
    pub key: PathBuf,
    /// Named on the command line (not only found by a walk).
    pub explicit: bool,
}

#[derive(Debug, Default)]
pub struct Expansion {
    pub inputs: Vec<Input>,
    /// Complete lines, ready to print.
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

/// An `--exclude` pattern. Without `/` it matches any file or directory name; with one, the
/// path relative to the walked directory. A trailing `/` restricts it to directories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exclude {
    pattern: String,
    dir_only: bool,
}

impl std::str::FromStr for Exclude {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let pattern = text.trim_end_matches('/');
        if pattern.is_empty() {
            return Err("must name a file or directory".into());
        }
        Ok(Self {
            pattern: pattern.into(),
            dir_only: pattern.len() < text.len(),
        })
    }
}

impl Exclude {
    fn matches(&self, relative: &Path, is_dir: bool) -> bool {
        if self.dir_only && !is_dir {
            return false;
        }
        let target = if self.pattern.contains('/') {
            let parts: Vec<_> = relative.iter().map(os_text).collect();
            parts.join("/")
        } else {
            os_text(relative.file_name().unwrap_or_default())
        };
        glob::matches(&self.pattern, &target)
    }
}

/// Expand files and directories into deduplicated inputs, in argument order.
///
/// A path that is not a directory (even a missing one) is passed through; parsing reports any
/// problem with it. `excludes` apply only to files found by a walk.
pub fn expand(paths: &[PathBuf], excludes: &[Exclude]) -> Expansion {
    let mut out = Expansion::default();
    for path in paths {
        let path = normalize(path);
        if path.is_dir() {
            out.add_directory(&path, excludes);
        } else {
            out.add_file(path);
        }
    }
    out.inputs = dedupe(out.inputs);
    out
}

impl Expansion {
    fn add_file(&mut self, path: PathBuf) {
        // `..py` has the stem `.` and `...py` the stem `..`, which would put the outputs in or
        // above the output directory itself.
        let stem = path
            .file_stem()
            .filter(|stem| *stem != "." && *stem != "..");
        match stem.map(PathBuf::from) {
            Some(key) => self.inputs.push(Input {
                path,
                key,
                explicit: true,
            }),
            None => self.errors.push(format!(
                "{}: error: cannot name its output; rename the file",
                path_text(&path)
            )),
        }
    }

    fn add_directory(&mut self, top: &Path, excludes: &[Exclude]) {
        let mut walk = Walk {
            top,
            excludes,
            found: Vec::new(),
            errors: Vec::new(),
        };
        walk.directory(Path::new(""));
        if walk.found.is_empty() && walk.errors.is_empty() {
            let shown = path_text(top);
            let warning = format!("warning: {shown}: no source files found");
            self.warnings.push(warning);
        }
        walk.found.sort_by(|a, b| a.0.cmp(&b.0));
        let found = walk.found.into_iter().map(|(_, input)| input);
        self.inputs.extend(found);
        self.errors.append(&mut walk.errors);
    }
}

/// `path` without `.` components and trailing separators.
fn normalize(path: &Path) -> PathBuf {
    let normal: PathBuf = path
        .components()
        .filter(|part| *part != Component::CurDir)
        .collect();
    if normal.as_os_str().is_empty() {
        ".".into()
    } else {
        normal
    }
}

struct Walk<'a> {
    top: &'a Path,
    excludes: &'a [Exclude],
    /// Files with their path relative to `top`.
    found: Vec<(PathBuf, Input)>,
    errors: Vec<String>,
}

impl Walk<'_> {
    /// Collect the files in the directory `relative` to the top, and below it.
    fn directory(&mut self, relative: &Path) {
        let directory = normalize(&self.top.join(relative));
        let entries = fs::read_dir(&directory).and_then(Iterator::collect::<io::Result<Vec<_>>>);
        let mut entries = match entries {
            Ok(entries) => entries,
            Err(err) => {
                self.errors.push(format!(
                    "{}: error: cannot read directory: {}",
                    path_text(&directory),
                    reason(&err)
                ));
                return;
            }
        };
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let relative = relative.join(entry.file_name());
            // Not following links, so a link to a directory is not walked.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if self.walks_into(&relative) {
                    self.directory(&relative);
                }
            } else if self.charts(&relative) {
                let path = normalize(&self.top.join(&relative));
                let key = relative.with_file_name(relative.file_stem().unwrap_or_default());
                let explicit = false;
                self.found.push((
                    relative,
                    Input {
                        path,
                        key,
                        explicit,
                    },
                ));
            }
        }
    }

    fn excluded(&self, relative: &Path, is_dir: bool) -> bool {
        self.excludes.iter().any(|e| e.matches(relative, is_dir))
    }

    fn walks_into(&self, relative: &Path) -> bool {
        let name = relative.file_name().unwrap_or_default();
        !is_hidden(name)
            && !SKIPPED_DIRS.iter().any(|skipped| name == *skipped)
            && !self.excluded(relative, true)
    }

    /// Whether a file is charted: a visible regular file (or a link to one in the walked
    /// directory) of a supported language that no pattern excludes.
    fn charts(&self, relative: &Path) -> bool {
        !is_hidden(relative.file_name().unwrap_or_default())
            && frontend_for_path(relative).is_ok()
            && self.top.join(relative).is_file()
            && !self.excluded(relative, false)
            && !self.leads_outside(relative)
    }

    /// Whether a file is a link to a file outside the walked directory. A checkout could use one
    /// to bring another file on the machine into its charts.
    fn leads_outside(&self, relative: &Path) -> bool {
        let path = self.top.join(relative);
        let inside =
            || Ok::<_, io::Error>(path.canonicalize()?.starts_with(self.top.canonicalize()?));
        path.is_symlink() && !inside().unwrap_or(false)
    }
}

fn is_hidden(name: &OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b".")
}

/// One input per file (by resolved path): the first way it was reached, explicit if any way was.
fn dedupe(found: Vec<Input>) -> Vec<Input> {
    let mut by_file: HashMap<PathBuf, usize> = HashMap::new();
    let mut out: Vec<Input> = Vec::new();
    for input in found {
        let file = fs::canonicalize(&input.path)
            .or_else(|_| std::path::absolute(&input.path))
            .unwrap_or_else(|_| input.path.clone());
        match by_file.get(&file) {
            Some(&first) => out[first].explicit |= input.explicit,
            None => {
                by_file.insert(file, out.len());
                out.push(input);
            }
        }
    }
    out
}

/// What went wrong, without the error number that `io::Error` adds.
pub fn reason(err: &io::Error) -> String {
    let text = err.to_string();
    match text.find(" (os error ") {
        Some(end) => text[..end].to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests;
