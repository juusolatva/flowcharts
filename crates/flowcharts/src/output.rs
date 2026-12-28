//! Write documents to disk.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};
use std::{fmt, fs};

use crate::inputs::reason;
use crate::ir::Document;
use crate::serialize::to_json;
use crate::text::{path_text, report};

/// Why a file or directory was not written.
#[derive(Debug)]
enum WriteError {
    /// A directory on the way is a symbolic link or junction.
    Link(PathBuf),
    Io(PathBuf, io::Error),
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Link(link) => {
                let link = path_text(link);
                write!(f, "refusing to write through symbolic link {link}")
            }
            Self::Io(path, err) => {
                write!(f, "cannot write {}: {}", path_text(path), reason(err))
            }
        }
    }
}

/// Writes documents below an output directory, reporting each file that cannot be written and
/// continuing with the rest.
///
/// The output tree may come from someone else (the default `flowcharts/` of a checkout), so
/// nothing is written through a link: a symbolic link or junction at the output directory or at
/// a directory below it is refused, and each file is written to a new temporary file and then
/// moved over the old name, which replaces a link there instead of following it.
pub struct Writer {
    outdir: PathBuf,
    /// Whether each directory could be created.
    dirs: HashMap<PathBuf, bool>,
    pub write_failed: bool,
}

impl Writer {
    pub fn new(outdir: impl Into<PathBuf>) -> Self {
        Self {
            outdir: outdir.into(),
            dirs: HashMap::new(),
            write_failed: false,
        }
    }

    /// Write `doc` to `OUTDIR/key.json`.
    pub fn write(&mut self, doc: &Document, key: &Path) {
        let inside = |part| matches!(part, Component::Normal(_));
        let target = self.outdir.join(key);
        if key.as_os_str().is_empty() || !key.components().all(inside) {
            let error = io::Error::other("it is outside the output directory");
            self.fail(&WriteError::Io(target, error));
            return;
        }
        let mut name: OsString = target.file_name().unwrap_or_default().into();
        name.push(".json");
        let target = target.with_file_name(name);
        match to_json(doc) {
            Ok(text) => self.save(&target, text.as_bytes()),
            Err(err) => self.fail(&WriteError::Io(target, err.into())),
        }
    }

    fn fail(&mut self, error: &WriteError) {
        report(&format!("error: {error}"));
        self.write_failed = true;
    }

    fn save(&mut self, target: &Path, data: &[u8]) {
        let directory = target.parent().unwrap_or(&self.outdir).to_owned();
        if !self.make_dir(&directory) {
            return;
        }
        if let Err(err) = replace(&directory, target, data) {
            self.fail(&WriteError::Io(target.into(), err));
        }
    }

    /// Create `directory` (the output directory or below it) once. A failure is reported once
    /// and remembered, and covers the directories below it.
    fn make_dir(&mut self, directory: &Path) -> bool {
        if let Some(&made) = self.dirs.get(directory) {
            return made;
        }
        let failed_above = directory
            .ancestors()
            .any(|parent| self.dirs.get(parent) == Some(&false));
        let made = !failed_above
            && match create_dirs(&self.outdir, directory) {
                Ok(()) => true,
                Err(error) => {
                    if let WriteError::Link(link) = &error {
                        // It covers everything else below the link.
                        self.dirs.insert(link.clone(), false);
                    }
                    self.fail(&error);
                    false
                }
            };
        self.dirs.insert(directory.into(), made);
        made
    }
}

/// Create the parents of `outdir` as given, then `outdir` and each directory below it on the
/// way to `directory`, refusing links.
fn create_dirs(outdir: &Path, directory: &Path) -> Result<(), WriteError> {
    if let Some(parent) = outdir.parent() {
        fs::create_dir_all(parent).map_err(|err| WriteError::Io(parent.into(), err))?;
    }
    let below = directory.strip_prefix(outdir).unwrap_or(Path::new(""));
    let mut path = outdir.to_path_buf();
    create_dir(&path)?;
    for part in below {
        path.push(part);
        create_dir(&path)?;
    }
    Ok(())
}

/// Create one directory unless it is there, refusing a link in its place.
fn create_dir(path: &Path) -> Result<(), WriteError> {
    // Also true for a junction: Windows marks both as standing for another path.
    if path.is_symlink() {
        return Err(WriteError::Link(path.into()));
    }
    fs::create_dir(path)
        .or_else(|err| if path.is_dir() { Ok(()) } else { Err(err) })
        .map_err(|err| WriteError::Io(path.into(), err))
}

/// Write `data` to a new file beside `target` and move it over `target`, so that a failed write
/// leaves the old file as it was.
///
/// The temporary file has a short random name (so any output name that fits also fits it). It
/// gets no more access than a regular file already at `target` had, so a private export stays
/// private.
fn replace(directory: &Path, target: &Path, data: &[u8]) -> io::Result<()> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".").suffix(".tmp").rand_bytes(16);
    // Created like any other output, as the umask allows; tempfile's own default is private.
    let create = |path: &Path| fs::File::create_new(path);
    let mut file = builder.make_in(directory, create)?;
    #[cfg(unix)]
    restrict_to(file.as_file(), target)?;
    file.write_all(data)?;
    // Not `persist`, which cannot move to a long path on Windows. Once moved, there is nothing
    // left at the temporary path for it to delete.
    let temporary = file.into_temp_path();
    fs::rename(&temporary, target)
}

/// Drop the permissions that an existing regular file at `target` did not grant. A link there
/// says nothing about our file, so it is not followed.
#[cfg(unix)]
fn restrict_to(file: &fs::File, target: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let Ok(existing) = fs::symlink_metadata(target) else {
        return Ok(());
    };
    if existing.is_file() {
        let current = file.metadata()?.permissions().mode();
        let allowed = current & (existing.permissions().mode() | !0o777);
        if allowed != current {
            file.set_permissions(fs::Permissions::from_mode(allowed))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
