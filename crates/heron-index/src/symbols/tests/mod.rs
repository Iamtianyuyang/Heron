use super::*;

use std::fs;
#[cfg(unix)]
use std::time::Duration;

fn write(root: &Path, relative: &str, source: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, source).unwrap();
}

#[cfg(unix)]
fn index_with_timeout(root: PathBuf) -> Result<IndexResult<Symbol>, String> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(index_plugin(&root));
    });
    receiver
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("indexing did not finish; a special file must never be opened"))
}

#[cfg(unix)]
fn create_file_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

fn create_directory_link(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        // A directory junction needs no privilege, unlike a file symlink.
        let status = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(link)
            .arg(target)
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "mklink /J exited with {status}"
            )))
        }
    }
}

#[cfg(unix)]
fn create_fifo(path: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    let result = unsafe { libc::mkfifo(path.as_ptr(), 0o600) };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[test]
fn indexes_links_when_anchor_and_test_exist() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "theory.md", "# Demo\n\n## Training Objective\n");
    write(root, "tests/test_x.py", "def test_present():\n    pass\n");
    write(
        root,
        "mod.py",
        "def train():\n    \"\"\"Doc.\n\n    Theory: theory.md#training-objective\n    Validation: tests/test_x.py::test_present\n    \"\"\"\n    return 1\n",
    );
    let result = index_plugin(root).unwrap();
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.symbols.len(), 1);
    assert_eq!(result.symbols[0].qualified_name, "train");
    assert_eq!(result.symbols[0].relative_path, "mod.py");
    assert!(matches!(
        result.symbols[0].theory[0].status,
        LinkStatus::Linked
    ));
    assert!(matches!(
        result.symbols[0].validation[0].status,
        LinkStatus::Linked
    ));
}

#[test]
fn reports_missing_anchor_and_test() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "theory.md", "# Only Heading\n");
    write(root, "tests/test_x.py", "def test_present():\n    pass\n");
    write(
        root,
        "mod.py",
        "def f():\n    \"\"\"Doc.\n\n    Theory: theory.md#missing\n    Validation: tests/test_x.py::test_absent\n    \"\"\"\n",
    );
    let result = index_plugin(root).unwrap();
    assert_eq!(result.symbols.len(), 1);
    assert!(matches!(
        result.symbols[0].theory[0].status,
        LinkStatus::Unlinked(_)
    ));
    assert!(matches!(
        result.symbols[0].validation[0].status,
        LinkStatus::Unlinked(_)
    ));
}

#[test]
fn ignores_tests_directory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "mod.py", "def f():\n    pass\n");
    write(root, "tests/test_mod.py", "def test_f():\n    pass\n");
    let result = index_plugin(root).unwrap();
    assert!(result
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "f"));
    assert!(result
        .symbols
        .iter()
        .all(|symbol| !symbol.relative_path.starts_with("tests/")));
}

#[cfg(unix)]
#[test]
fn excludes_a_file_link_into_tests() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "tests/real.py", "def test_hidden():\n    pass\n");
    write(root, "code/visible.py", "def visible():\n    pass\n");
    create_file_link(&root.join("tests/real.py"), &root.join("code/helper.py"))
        .expect("failed to create the test file link");

    let result = index_plugin(root).unwrap();
    let names: Vec<&str> = result
        .symbols
        .iter()
        .map(|symbol| symbol.qualified_name.as_str())
        .collect();
    assert_eq!(names, vec!["visible"]);
}

#[test]
fn excludes_a_tests_directory_in_any_case() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "mod.py", "def f():\n    pass\n");
    write(root, "Tests/test_mod.py", "def test_f():\n    pass\n");
    write(root, "TESTS/other.py", "def test_other():\n    pass\n");
    let result = index_plugin(root).unwrap();
    assert_eq!(result.symbols.len(), 1);
    assert_eq!(result.symbols[0].qualified_name, "f");
}

#[test]
fn excludes_runtime_directories_the_revision_hash_ignores() {
    // A plugin developed in place holds a virtual environment and maybe
    // installed JS packages. Walking them would exceed the discovered-file
    // bound and index files the revision hash never sees.
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "mod.py", "def f():\n    pass\n");
    for index in 0..4 {
        write(
            root,
            &format!(".venv/lib/site-packages/mod{index}.py"),
            "def hidden():\n    pass\n",
        );
        write(
            root,
            &format!("node_modules/pkg/mod{index}.py"),
            "def hidden():\n    pass\n",
        );
    }
    let limits = Limits {
        max_discovered_files: 2,
        ..Limits::default()
    };
    let run = index_plugin_with(root, limits).expect("runtime directories must not be walked");
    assert_eq!(run.result.symbols.len(), 1);
    assert_eq!(run.result.symbols[0].qualified_name, "f");
    assert!(
        run.result.diagnostics.is_empty(),
        "{:?}",
        run.result.diagnostics
    );
}

#[test]
fn errors_do_not_include_absolute_plugin_paths() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "one.py", "def one():\n    pass\n");
    write(root, "two.py", "def two():\n    pass\n");
    let limits = Limits {
        max_total_source_bytes: 20,
        ..Limits::default()
    };
    let error = index_plugin_with(root, limits).unwrap_err();
    assert!(
        error.contains("20 bytes total source limit"),
        "unexpected error: {error}"
    );
    let canonical = root.canonicalize().unwrap();
    assert!(
        !error.contains(&canonical.display().to_string()),
        "the error must not name the absolute plugin root: {error}"
    );
    assert!(
        !error.contains(&root.display().to_string()),
        "the error must not name the absolute plugin root: {error}"
    );

    // A per-file problem becomes a diagnostic whose path is relative.
    let limits = Limits {
        source_file_bytes: 4,
        ..Limits::default()
    };
    let run = index_plugin_with(root, limits).unwrap();
    assert!(
        run.result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.path == "one.py"),
        "{:?}",
        run.result.diagnostics
    );
}

#[test]
fn indexes_class_methods_and_nested_classes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "mod.py",
        "class Outer:\n    def method(self):\n        pass\n\n    class Inner:\n        def nested(self):\n            pass\n",
    );
    let result = index_plugin(root).unwrap();
    let names: Vec<&str> = result
        .symbols
        .iter()
        .map(|symbol| symbol.qualified_name.as_str())
        .collect();
    assert_eq!(names, vec!["Outer.method", "Outer.Inner.nested"]);
}

#[test]
fn matches_uppercase_python_extension() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "MOD.PY", "def upper():\n    pass\n");
    let result = index_plugin(root).unwrap();
    assert_eq!(result.symbols.len(), 1);
    assert_eq!(result.symbols[0].qualified_name, "upper");
}

#[test]
fn rejects_an_oversized_reference() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "big.md",
        &"a".repeat((Limits::default().reference_file_bytes + 1) as usize),
    );
    write(
        root,
        "mod.py",
        "def f():\n    \"\"\"Doc.\n\n    Theory: big.md\n    \"\"\"\n",
    );
    let result = index_plugin(root).unwrap();
    match &result.symbols[0].theory[0].status {
        LinkStatus::Unlinked(reason) => {
            assert!(reason.contains("2 MiB"), "unexpected reason: {reason}")
        }
        LinkStatus::Linked => panic!("an oversized reference must not be linked"),
    }
}

#[test]
fn distinct_reference_reads_count_toward_the_total_budget() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for path in ["a.md", "b.md", "c.md", "d.md"] {
        write(root, path, &"a".repeat(16));
    }
    let source = "def f():\n    \"\"\"Theory: a.md, b.md, c.md, d.md\"\"\"\n";
    write(root, "mod.py", source);
    let aggregate_limit = source.len() as u64 + 2 * 16;
    let limits = Limits {
        max_total_source_bytes: aggregate_limit,
        ..Limits::default()
    };

    let error = index_plugin_with(root, limits).unwrap_err();
    assert!(
        error.contains(&format!("{aggregate_limit} bytes total source limit")),
        "unexpected error: {error}"
    );
    assert!(
        error.contains("c.md"),
        "the third reference must cross the budget: {error}"
    );
}

#[test]
fn skips_an_undecodable_source_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("bad.py"), [0xFF_u8, 0xFE, 0x00]).unwrap();
    write(root, "good.py", "def good():\n    pass\n");
    let result = index_plugin(root).unwrap();
    assert_eq!(result.symbols.len(), 1);
    assert_eq!(result.symbols[0].qualified_name, "good");
    assert_eq!(result.diagnostics.len(), 1);
    assert_eq!(result.diagnostics[0].path, "bad.py");
    assert!(
        result.diagnostics[0].reason.contains("not valid UTF-8"),
        "unexpected reason: {}",
        result.diagnostics[0].reason
    );
}

#[test]
fn skips_an_oversized_source_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "big.py", &"a".repeat(64));
    write(root, "good.py", "def good():\n    pass\n");
    let limits = Limits {
        source_file_bytes: 32,
        ..Limits::default()
    };
    let run = index_plugin_with(root, limits).unwrap();
    assert_eq!(run.result.symbols.len(), 1);
    assert_eq!(run.result.symbols[0].qualified_name, "good");
    assert_eq!(run.result.diagnostics.len(), 1);
    assert_eq!(run.result.diagnostics[0].path, "big.py");
    assert!(
        run.result.diagnostics[0]
            .reason
            .contains("exceeds the 32 bytes source file limit"),
        "unexpected reason: {}",
        run.result.diagnostics[0].reason
    );
}

#[test]
fn over_cap_source_probes_count_toward_the_total_budget() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source_file_bytes = 32_u64;
    for index in 0..4 {
        write(
            root,
            &format!("file{index}.py"),
            &"x".repeat((source_file_bytes + 1) as usize),
        );
    }
    // Two probes fit; the third crosses this small test budget. The fourth
    // file must never be reached.
    let aggregate_limit = 3 * (source_file_bytes + 1) - 1;
    let limits = Limits {
        source_file_bytes,
        max_total_source_bytes: aggregate_limit,
        ..Limits::default()
    };

    let error = index_plugin_with(root, limits).unwrap_err();
    assert!(
        error.contains(&format!("{aggregate_limit} bytes total source limit")),
        "unexpected error: {error}"
    );
    assert!(
        error.contains("file2.py"),
        "the third over-cap probe must fail the index: {error}"
    );
}

#[test]
fn errors_when_discovered_files_exceed_the_limit() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for index in 0..3 {
        write(root, &format!("file{index}.py"), "def f():\n    pass\n");
    }
    let limits = Limits {
        max_discovered_files: 2,
        ..Limits::default()
    };
    let error = index_plugin_with(root, limits).unwrap_err();
    assert!(
        error.contains("discovered-file limit"),
        "unexpected error: {error}"
    );
}

#[test]
fn errors_when_discovered_directories_exceed_the_limit() {
    let temp = tempfile::tempdir().unwrap();
    for index in 0..3 {
        fs::create_dir(temp.path().join(format!("empty{index}"))).unwrap();
    }
    let directory_limit = 2;
    let limits = Limits {
        max_discovered_directories: directory_limit,
        ..Limits::default()
    };

    let error = index_plugin_with(temp.path(), limits).unwrap_err();
    assert!(
        error.contains(&format!(
            "{directory_limit} discovered-directory limit at `"
        )),
        "unexpected error: {error}"
    );
    assert!(
        !error.contains(&temp.path().canonicalize().unwrap().display().to_string()),
        "the error must not name the absolute plugin root: {error}"
    );
}

#[test]
fn errors_when_total_source_bytes_exceed_the_limit() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "one.py", "def one():\n    pass\n");
    write(root, "two.py", "def two():\n    pass\n");
    let limits = Limits {
        max_total_source_bytes: 20,
        ..Limits::default()
    };
    let error = index_plugin_with(root, limits).unwrap_err();
    assert!(
        error.contains("20 bytes total source limit"),
        "unexpected error: {error}"
    );
}

mod limits;
