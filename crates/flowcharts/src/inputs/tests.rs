use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::*;

fn tree(files: &[&str]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    for file in files {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "pass\n").unwrap();
    }
    root
}

fn keys(expansion: &Expansion) -> Vec<String> {
    let keys = expansion.inputs.iter();
    keys.map(|i| path_text(&i.key).replace('\\', "/")).collect()
}

fn walk(root: &Path, excludes: &[&str]) -> Vec<String> {
    let excludes: Vec<Exclude> = excludes.iter().map(|e| e.parse().unwrap()).collect();
    keys(&expand(&[root.into()], &excludes))
}

#[test]
fn a_walk_is_sorted_and_keyed_by_relative_path() {
    let root = tree(&[
        "z.py",
        "pkg/__init__.py",
        "pkg/io/load.py",
        "X.PY",
        "app.go",
        "notes.txt",
    ]);
    let expected = ["X", "app", "pkg/__init__", "pkg/io/load", "z"];
    assert_eq!(walk(root.path(), &[]), expected);
    assert_eq!(
        walk(&root.path().join("pkg/"), &[]),
        ["__init__", "io/load"]
    );
    assert_eq!(
        walk(&root.path().join("./pkg/."), &[]),
        ["__init__", "io/load"]
    );
}

#[test]
fn hidden_vendored_and_cached_files_are_skipped() {
    let files = [
        ".venv/x.py",
        ".h.py",
        "__pycache__/c.py",
        "vendor/v.go",
        "ok.py",
    ];
    let root = tree(&files);
    assert_eq!(walk(root.path(), &[]), ["ok"]);
    assert_eq!(walk(&root.path().join(".venv"), &[]), ["x"]);
}

#[test]
fn exclude_patterns() {
    let root = tree(&["a.py", "pkg/m.py", "pkg/sub/s.py", "venv/v.py", "x_pb2.py"]);
    for (pattern, expected) in [
        ("venv", "a pkg/m pkg/sub/s x_pb2"),
        ("*_pb2.py", "a pkg/m pkg/sub/s venv/v"),
        ("pkg/*", "a venv/v x_pb2"),
        ("pkg/", "a venv/v x_pb2"),
        ("m.py/", "a pkg/m pkg/sub/s venv/v x_pb2"),
        ("PKG", "a pkg/m pkg/sub/s venv/v x_pb2"),
        ("pkg/sub/", "a pkg/m venv/v x_pb2"),
    ] {
        assert_eq!(
            walk(root.path(), &[pattern]).join(" "),
            expected,
            "{pattern}"
        );
    }
    // Files named on the command line are charted whatever the patterns say.
    let excludes = ["a.py".parse().unwrap()];
    assert_eq!(keys(&expand(&[root.path().join("a.py")], &excludes)), ["a"]);
    assert!("/".parse::<Exclude>().is_err());
}

#[test]
fn a_file_reached_twice_is_charted_once() {
    let root = tree(&["d/e.py"]);
    let directory = root.path().join("d");
    let expansion = expand(&[directory.clone(), directory.join("e.py")], &[]);
    assert_eq!(keys(&expansion), ["e"]);
    assert!(expansion.inputs[0].explicit);
}

#[test]
fn problems_with_paths() {
    let root = tree(&["d/x.py"]);
    fs::create_dir(root.path().join("empty")).unwrap();
    let path = |name: &str| root.path().join(name);
    let expansion = expand(&[path("nope.py"), path("...py"), path("empty")], &[]);
    assert_eq!(keys(&expansion), ["nope"]); // parsing reports the missing file
    let shown = |name: &str| path_text(&path(name));
    let error = "error: cannot name its output; rename the file";
    assert_eq!(expansion.errors, [format!("{}: {error}", shown("...py"))]);
    let warning = format!("warning: {}: no source files found", shown("empty"));
    assert_eq!(expansion.warnings, [warning]);
    assert!(expand(&[path("d"), path("d")], &[]).warnings.is_empty());
}

#[cfg(unix)]
#[test]
fn links_are_charted_only_to_files_in_the_walked_directory() {
    use std::os::unix::fs::symlink;
    let root = tree(&[
        "real/m.py",
        "src/a.py",
        "src/.hidden/h.py",
        "src-other/o.py",
    ]);
    let src = root.path().join("src");
    symlink(root.path().join("real"), src.join("dir")).unwrap();
    symlink(".hidden/h.py", src.join("inside.py")).unwrap();
    symlink(root.path().join("real/m.py"), src.join("outside.py")).unwrap();
    symlink("../src-other/o.py", src.join("relative.py")).unwrap();
    symlink("outside.py", src.join("chain.py")).unwrap();
    symlink(root.path().join("gone.py"), src.join("broken.py")).unwrap();
    assert_eq!(walk(&src, &[]), ["a", "inside"]);
    assert_eq!(walk(&src.join("dir"), &[]), ["m"]); // named directly
    assert_eq!(walk(&src.join("outside.py"), &[]), ["outside"]);
    symlink(&src, root.path().join("ln")).unwrap();
    assert_eq!(walk(&root.path().join("ln"), &[]), ["a", "inside"]);
}

#[cfg(unix)]
#[test]
fn an_unreadable_directory_is_an_error_and_the_walk_continues() {
    use std::os::unix::fs::PermissionsExt;
    let root = tree(&["locked/x.py", "ok.py"]);
    let locked = root.path().join("locked");
    let set = |mode| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
    set(0);
    let readable = fs::read_dir(&locked).is_ok(); // root can read everything
    let expansion = expand(&[root.path().into()], &[]);
    let excluded = expand(&[root.path().into()], &["locked/".parse().unwrap()]);
    set(0o755);
    if readable {
        return;
    }
    assert_eq!(keys(&expansion), ["ok"]);
    let message = "error: cannot read directory: Permission denied";
    assert_eq!(
        expansion.errors,
        [format!("{}: {message}", path_text(&locked))]
    );
    assert!(excluded.errors.is_empty());
}

fn collision(inputs: &[(&str, &str)]) -> Option<String> {
    let inputs: Vec<_> = inputs
        .iter()
        .map(|(path, key)| Input {
            path: PathBuf::from(path),
            key: PathBuf::from(key),
            explicit: true,
        })
        .collect();
    let reserved = Reserved {
        key: "callgraph",
        reason: "it is reserved",
    };
    let message = collision_error(&inputs, &[reserved])?;
    let text = message
        .strip_prefix("error: output name collision: ")
        .unwrap();
    let hint = "; run them separately with different --output directories";
    Some(text.strip_suffix(hint).unwrap_or(text).to_owned())
}

#[test]
fn outputs_that_would_overlap_are_errors() {
    for (inputs, expected) in [
        (
            [("a/x.py", "x"), ("b/x.py", "x")],
            "a/x.py and b/x.py both map to 'x'",
        ),
        (
            [("A.py", "A"), ("a.py", "a")],
            "A.py and a.py map to 'A' and 'a', which differ only in case",
        ),
        (
            [("p/mod/i.py", "mod/i"), ("p/mod.py", "mod")],
            "p/mod.py maps to 'mod' and p/mod/i.py to 'mod/i', which would share the directory \
             'mod'",
        ),
        (
            [("A.py", "A"), ("a/foo.py", "a/foo")],
            "A.py maps to 'A' and a/foo.py to 'a/foo', which would share the directory 'A' (the \
             names differ only in case)",
        ),
        (
            [("x.py", "x"), ("callgraph.py", "callgraph")],
            "callgraph.py maps to 'callgraph'; it is reserved",
        ),
        (
            [("x.py", "x"), ("CallGraph.py", "CallGraph")],
            "CallGraph.py maps to 'CallGraph', which differs only in case from 'callgraph'; it \
             is reserved",
        ),
    ] {
        assert_eq!(collision(&inputs).as_deref(), Some(expected));
    }
}

#[test]
fn names_that_only_look_alike_do_not_collide() {
    assert_eq!(collision(&[("m.py", "m"), ("m_extra.py", "m_extra")]), None);
    assert_eq!(collision(&[("a.py", "sub/callgraph"), ("b.py", "b")]), None);
    // Case is compared per character: "ß" is not "ss", but "σ" and "ς" clash.
    assert_eq!(collision(&[("ß.py", "ß"), ("ss.py", "ss")]), None);
    assert!(collision(&[("σ.py", "σ"), ("ς.py", "ς")]).is_some());
}
