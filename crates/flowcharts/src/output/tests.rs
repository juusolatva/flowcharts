use std::fs;
use std::path::Path;

use super::*;

fn document(name: &str) -> Document {
    Document {
        source: name.into(),
        language: "python",
        functions: vec![],
        module_name: String::new(),
        module: None,
        schema_version: crate::ir::SCHEMA_VERSION,
    }
}

fn write(outdir: &Path, keys: &[&str]) -> bool {
    let mut writer = Writer::new(outdir);
    for key in keys {
        writer.write(&document(key), Path::new(key));
    }
    !writer.write_failed
}

/// Every file below `root`, relative to it.
fn files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        if path.is_dir() {
            out.extend(files(&path).into_iter().map(|f| format!("{name}/{f}")));
        } else {
            out.push(name);
        }
    }
    out.sort();
    out
}

#[test]
fn keys_become_paths_and_only_the_extension_is_added() {
    let root = tempfile::tempdir().unwrap();
    assert!(write(&root.path().join("a/out"), &["m", "pkg/io/v1.2"]));
    assert_eq!(
        files(root.path()),
        ["a/out/m.json", "a/out/pkg/io/v1.2.json"]
    );
}

#[test]
fn keys_outside_the_output_directory_are_refused() {
    let root = tempfile::tempdir().unwrap();
    for key in ["", "..", "../x", "a/../../x", "/tmp/x"] {
        assert!(!write(&root.path().join("out"), &[key]), "{key}");
    }
    assert!(files(root.path()).is_empty());
}

#[test]
fn a_file_in_the_way_fails_only_what_needs_it() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("pkg"), "").unwrap();
    assert!(!write(root.path(), &["pkg/a", "pkg/sub/b", "c"]));
    assert_eq!(files(root.path()), ["c.json", "pkg"]);
}

#[test]
fn a_failed_write_leaves_no_temporary_file() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("m.json")).unwrap();
    assert!(!write(root.path(), &["m"]));
    assert!(files(root.path()).is_empty());
}

#[test]
fn the_longest_file_names_still_fit() {
    let root = tempfile::tempdir().unwrap();
    assert!(write(root.path(), &[&"x".repeat(250)]));
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_links() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let (out, elsewhere) = (root.path().join("out"), root.path().join("elsewhere"));
    fs::create_dir(&elsewhere).unwrap();
    symlink(&elsewhere, &out).unwrap();
    assert!(!write(&out, &["m"]), "a linked output directory");
    fs::remove_file(&out).unwrap();

    fs::create_dir(&out).unwrap();
    symlink(&elsewhere, out.join("pkg")).unwrap();
    assert!(
        !write(&out, &["pkg/a", "pkg/sub/b", "c"]),
        "a linked subdirectory"
    );
    assert_eq!(files(&elsewhere), [""; 0]);
    assert!(out.join("c.json").exists());

    // A link at a file's own name is replaced, not followed.
    let precious = elsewhere.join("precious");
    fs::write(&precious, "keep").unwrap();
    symlink(&precious, out.join("m.json")).unwrap();
    fs::hard_link(&precious, out.join("n.json")).unwrap();
    assert!(write(&out, &["m", "n"]));
    assert_eq!(fs::read_to_string(&precious).unwrap(), "keep");
    assert!(!out.join("m.json").is_symlink());
}

#[cfg(unix)]
#[test]
fn a_rewritten_file_gets_no_more_access_than_it_had() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let mode = |name: &str| {
        let metadata = fs::metadata(root.path().join(name)).unwrap();
        metadata.permissions().mode() & 0o777
    };
    fs::write(root.path().join("plain"), "").unwrap();
    assert!(write(root.path(), &["m"]));
    assert_eq!(mode("m.json"), mode("plain"));
    let private = fs::Permissions::from_mode(0o600);
    fs::set_permissions(root.path().join("m.json"), private).unwrap();
    assert!(write(root.path(), &["m"]));
    assert_eq!(mode("m.json"), 0o600);
}

/// `Path::is_symlink` is true for junctions too, which need no privileges to create.
#[cfg(windows)]
#[test]
fn nothing_is_written_through_junctions() {
    let root = tempfile::tempdir().unwrap();
    let (out, elsewhere) = (root.path().join("out"), root.path().join("elsewhere"));
    fs::create_dir(&elsewhere).unwrap();
    let join = |link: &Path| {
        let mut command = std::process::Command::new("cmd");
        let command = command
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(&elsewhere);
        assert!(command.output().unwrap().status.success());
    };
    join(&out);
    assert!(!write(&out, &["m"]), "a joined output directory");
    fs::remove_dir(&out).unwrap();

    fs::create_dir(&out).unwrap();
    join(&out.join("pkg"));
    let keys = ["pkg/a", "pkg/sub/b", "c"];
    assert!(!write(&out, &keys), "a joined subdirectory");
    assert_eq!(files(&elsewhere), [""; 0]);
    assert!(out.join("c.json").exists());
}
