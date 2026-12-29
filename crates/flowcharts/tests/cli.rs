//! The command line, run as a program.

#![allow(clippy::unwrap_used)] // in the helpers; clippy.toml covers the tests themselves

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

struct Run {
    code: Option<i32>,
    messages: String,
}

fn project(files: &[(&str, &str)]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = root.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    root
}

/// Run in `root`, writing to `root/out`.
fn run(root: &Path, args: &[&str]) -> Run {
    let done = Command::new(env!("CARGO_BIN_EXE_flowcharts"))
        .args(args)
        .args(["-o", "out"])
        .current_dir(root)
        .output()
        .unwrap();
    Run {
        code: done.status.code(),
        messages: String::from_utf8(done.stderr).unwrap(),
    }
}

fn json(root: &Path, name: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(root.join("out").join(name)).unwrap()).unwrap()
}

fn names(document: &Value) -> Vec<&str> {
    let functions = document["functions"].as_array().unwrap().iter();
    functions.map(|f| f["qualname"].as_str().unwrap()).collect()
}

#[test]
fn a_directory_gives_one_linked_document_per_file() {
    let root = project(&[
        (
            "src/app.py",
            "from pkg import io\ndef main():\n    io.load()\n",
        ),
        ("src/pkg/io.py", "def load(): pass\n"),
        ("src/pkg/__init__.py", ""),
    ]);
    let done = run(root.path(), &["src"]);
    assert_eq!((done.code, done.messages.as_str()), (Some(0), ""));
    let app = json(root.path(), "app.json");
    assert_eq!(app["schema_version"], 3);
    assert_eq!(
        app["source"],
        Path::new("src").join("app.py").to_str().unwrap()
    );
    let target = &app["functions"][0]["calls"][0]["target"];
    assert_eq!(
        (&target["module"], &target["qualname"]),
        (&"pkg.io".into(), &"load".into())
    );
    assert_eq!(json(root.path(), "pkg/io.json")["module_name"], "pkg.io");
}

#[test]
fn go_files_of_one_package_are_linked_and_tests_can_be_excluded() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/go_pkg");
    let root = project(&[]);
    let done = run(
        root.path(),
        &[fixtures.to_str().unwrap(), "--exclude", "*_test.go"],
    );
    assert_eq!((done.code, done.messages.as_str()), (Some(0), ""));
    let login = json(root.path(), "internal/auth/login.json");
    let calls = login["functions"][0]["calls"].as_array().unwrap();
    assert!(calls.iter().any(|c| c["target"]["qualname"] == "signToken"));
    assert!(
        !root
            .path()
            .join("out/internal/auth/login_test.json")
            .exists()
    );
    assert!(!root.path().join("out/vendor").exists());
}

#[test]
fn problems_in_one_file_do_not_stop_the_others() {
    let root = project(&[
        ("src/bad.py", "def f(:\n    pass\n\ndef g(): pass\n"),
        ("src/null.py", "x = '\0'\n"),
        ("src/ok.py", "def f(): pass\n"),
    ]);
    let done = run(root.path(), &["src", "missing.py", "notes.txt"]);
    assert_eq!(done.code, Some(1));
    let bad = Path::new("src").join("bad.py");
    let null = Path::new("src").join("null.py");
    for message in [
        format!(
            "{}:1: warning: syntax error in 'f'; function skipped",
            bad.display()
        ),
        format!(
            "{}: error: source code cannot contain null bytes",
            null.display()
        ),
        "missing.py: error: no such file".into(),
        "notes.txt: error: unsupported file type '.txt'".into(),
    ] {
        assert!(
            done.messages.lines().any(|m| m == message),
            "{message}\n{}",
            done.messages
        );
    }
    assert_eq!(names(&json(root.path(), "bad.json")), ["g"]);
    assert_eq!(names(&json(root.path(), "ok.json")), ["f"]);
}

#[test]
fn an_output_collision_writes_nothing() {
    let root = project(&[("foo.py", ""), ("foo.go", "package foo\n")]);
    let done = run(root.path(), &["foo.py", "foo.go"]);
    assert_eq!(done.code, Some(1));
    assert!(done.messages.contains("both map to 'foo'"));
    assert!(!root.path().join("out").exists());
}

#[test]
fn function_selection() {
    let source = "def a(): pass\nclass C:\n    def é(self): pass\ndef broken(:\n    pass\na()\n";
    let root = project(&[("m.py", source)]);
    // A decomposed name finds the chart too, and warnings about other functions are left out.
    let done = run(root.path(), &["m.py", "--function", "a", "C.e\u{301}"]);
    assert_eq!((done.code, done.messages.as_str()), (Some(0), ""));
    let document = json(root.path(), "m.json");
    assert_eq!(names(&document), ["a", "C.é"]);
    assert!(document["module"].is_null());

    let done = run(root.path(), &["m.py", "--function", "nope", "nope", "a"]);
    assert_eq!(done.code, Some(1));
    let expected = "error: unknown function 'nope'; available: a, C.é, <module>, broken (skipped)";
    assert_eq!(done.messages.trim_end(), expected);

    let done = run(
        root.path(),
        &["m.py", "--function", "<module>", "--function", "broken"],
    );
    assert_eq!(done.code, Some(1));
    assert!(done.messages.contains("syntax error in 'broken'"));
    let document = json(root.path(), "m.json");
    assert!(names(&document).is_empty() && document["module"].is_object());
}

#[test]
fn a_file_with_nothing_to_chart_is_a_warning_only_when_named() {
    let root = project(&[("d/empty.py", "x = 1\n")]);
    let path = Path::new("d").join("empty.py");
    let done = run(root.path(), &[path.to_str().unwrap()]);
    let expected = format!("warning: {}: nothing to chart", path.display());
    assert_eq!(
        (done.code, done.messages.trim_end()),
        (Some(0), expected.as_str())
    );
    assert_eq!(run(root.path(), &["d"]).messages, "");
}

#[test]
fn chart_options_reach_the_frontend() {
    let source = "def f(a):\n    n = 0\n    g()\n    return n\ng()\n";
    let root = project(&[("m.py", source)]);
    let options = [
        "--variables",
        "--no-parameters",
        "--no-returns",
        "--no-module",
    ];
    let labels = |args: &[&str]| -> Vec<String> {
        assert_eq!(run(root.path(), args).code, Some(0));
        let document = json(root.path(), "m.json");
        assert_eq!(document["module"].is_null(), args.contains(&"--no-module"));
        let nodes = document["functions"][0]["nodes"].as_array().unwrap().iter();
        nodes
            .map(|n| n["label"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(labels(&["m.py"]), ["def f(a)", "end", "g()", "return n"]);
    let all: Vec<_> = ["m.py"].into_iter().chain(options).collect();
    assert_eq!(
        labels(&all),
        ["def f(...)", "end", "n = 0", "g()", "return"]
    );
    let short = labels(&["m.py", "--max-label", "4"]);
    assert_eq!(short, ["def…", "end", "g()", "ret…"]);
}

#[test]
fn wrong_usage_exits_2() {
    let root = project(&[("m.py", "")]);
    for args in [
        &[][..],
        &["m.py", "--max-label", "0"],
        &["m.py", "--exclude", "/"],
        &["m.py", "-f", "gif"],
    ] {
        assert_eq!(run(root.path(), args).code, Some(2), "{args:?}");
    }
}

/// `depth` nested `if` statements in a function.
fn nested(depth: usize) -> String {
    let lines = (1..=depth).map(|n| format!("{}if x:\n", " ".repeat(n)));
    let body: String = lines.collect();
    format!(
        "def f():\n{body}{}g()\ndef ok(): pass\n",
        " ".repeat(depth + 1)
    )
}

#[test]
fn code_nested_too_deeply_skips_only_its_function() {
    let elifs = "    elif x:\n        g()\n".repeat(5000);
    let elifs = format!("def f():\n    if x:\n        g()\n{elifs}def ok(): pass\n");
    let blocks = format!(
        "package p\nfunc f() {{ {}{} }}\nfunc ok() {{}}\n",
        "{".repeat(5000),
        "}".repeat(5000)
    );
    for (name, source) in [("b.py", elifs), ("c.go", blocks)] {
        let root = project(&[(name, &source)]);
        let done = run(root.path(), &[name]);
        assert_eq!(done.code, Some(1), "{name}: {}", done.messages);
        let expected = "warning: 'f' is too deeply nested to chart; function skipped";
        assert!(done.messages.contains(expected), "{}", done.messages);
        let document = json(root.path(), &format!("{}.json", &name[..1]));
        assert_eq!(names(&document), ["ok"]);
    }
}

#[test]
fn deep_but_ordinary_code_is_charted() {
    let sum = vec!["1"; 20_000].join(" + ");
    let source = format!("{}def total():\n    return {sum}\n", nested(400));
    let root = project(&[("m.py", &source)]);
    let done = run(root.path(), &["m.py"]);
    assert_eq!((done.code, done.messages.as_str()), (Some(0), ""));
    assert_eq!(names(&json(root.path(), "m.json")), ["f", "ok", "total"]);
}

#[cfg(target_os = "linux")]
#[test]
fn odd_file_names_are_kept_in_json_and_escaped_in_messages() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let root = project(&[("src/a\nb\x1b.py", "def f(:\n    pass\n")]);
    let name = OsStr::from_bytes(b"bad-\xff.py");
    fs::write(root.path().join("src").join(name), "f()\n").unwrap();
    let done = run(root.path(), &["src"]);
    let expected = "src/a\\nb\\x1b.py:1: warning: syntax error in 'f'; function skipped\n";
    assert_eq!((done.code, done.messages.as_str()), (Some(1), expected));
    let output = root
        .path()
        .join("out")
        .join(OsStr::from_bytes(b"bad-\xff.json"));
    let text = fs::read_to_string(output).unwrap();
    assert!(text.contains(r#""source": "src/bad-\udcff.py""#));
    assert!(text.contains(r#""label": "module bad-\\xff""#));
}

#[test]
fn a_file_over_the_size_limit_does_not_stop_the_others() {
    let limit = 8 << 20;
    let code = "def f(): pass\n";
    let fits = format!("{code}{}", "\n".repeat(limit - code.len()));
    let large = format!("{fits}\n");
    let root = project(&[("src/fits.py", &fits), ("src/large.py", &large)]);
    let done = run(root.path(), &["src"]);
    assert_eq!(done.code, Some(1));
    let path = Path::new("src").join("large.py");
    let message = format!("{}: error: file is larger than 8 MiB\n", path.display());
    assert_eq!(done.messages, message);
    assert_eq!(names(&json(root.path(), "fits.json")), ["f"]);
    assert!(!root.path().join("out/large.json").exists());
}
