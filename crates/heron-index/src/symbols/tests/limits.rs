use super::*;

#[test]
fn errors_when_directory_depth_exceeds_the_limit() {
    let temp = tempfile::tempdir().unwrap();
    let mut directory = temp.path().to_path_buf();
    for level in 0..10 {
        directory = directory.join(format!("d{level}"));
        fs::create_dir(&directory).unwrap();
    }
    write(&directory, "mod.py", "def f():\n    pass\n");
    let limits = Limits {
        max_directory_depth: 3,
        ..Limits::default()
    };
    let error = index_plugin_with(temp.path(), limits).unwrap_err();
    assert!(
        error.contains("directory depth limit"),
        "unexpected error: {error}"
    );
    assert!(
        error.contains("d0/d1/d2/d3"),
        "the error must name the plugin-relative directory: {error}"
    );
    assert!(
        !error.contains(&temp.path().canonicalize().unwrap().display().to_string()),
        "the error must not name the absolute plugin root: {error}"
    );
}

#[test]
fn errors_when_python_nesting_exceeds_the_limit() {
    let temp = tempfile::tempdir().unwrap();
    let mut source = String::new();
    for level in 0..40 {
        source.push_str(&"    ".repeat(level));
        source.push_str(&format!("class C{level}:\n"));
    }
    source.push_str(&"    ".repeat(40));
    source.push_str("pass\n");
    write(temp.path(), "deep.py", &source);
    let limits = Limits {
        max_ast_depth: 8,
        ..Limits::default()
    };
    let error = index_plugin_with(temp.path(), limits).unwrap_err();
    assert!(
        error.contains("AST nesting limit"),
        "unexpected error: {error}"
    );
    assert!(
        error.contains("deep.py"),
        "error must name the path: {error}"
    );
}

#[test]
fn errors_when_ast_nodes_exceed_the_limit() {
    let temp = tempfile::tempdir().unwrap();
    let mut source = String::new();
    for index in 0..10 {
        source.push_str(&format!("def f{index}():\n    pass\n"));
    }
    write(temp.path(), "wide.py", &source);
    let limits = Limits {
        max_ast_nodes: 5,
        ..Limits::default()
    };
    let error = index_plugin_with(temp.path(), limits).unwrap_err();
    assert!(
        error.contains("AST node limit"),
        "unexpected error: {error}"
    );
}

#[test]
fn errors_when_an_enormous_function_body_exceeds_the_ast_limit() {
    let temp = tempfile::tempdir().unwrap();
    let statement = "   pass\n";
    let header = "def enormous():\n";
    let statement_count =
        (crate::walk::SOURCE_FILE_LIMIT as usize - header.len()) / statement.len();
    let source = format!("{header}{}", statement.repeat(statement_count));
    assert_eq!(source.len() as u64, crate::walk::SOURCE_FILE_LIMIT);
    write(temp.path(), "body.py", &source);
    let node_limit = 1_024;
    let limits = Limits {
        max_ast_nodes: node_limit,
        ..Limits::default()
    };

    let error = index_plugin_with(temp.path(), limits).unwrap_err();
    assert!(
        error.contains(&format!("{node_limit} AST node limit")),
        "unexpected error: {error}"
    );
    assert!(error.contains("body.py"), "unexpected error: {error}");
}

#[test]
fn caps_references_per_symbol_and_reads_each_file_once() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "theory.md", "# Heading\n");
    let mut source = String::from("def f():\n    \"\"\"Doc.\n\n    Theory: ");
    for _ in 0..40 {
        source.push_str("theory.md, ");
    }
    source.push_str("\"\"\"\n");
    write(root, "mod.py", &source);
    let run = index_plugin_with(root, Limits::default()).unwrap();
    assert_eq!(run.result.symbols.len(), 1);
    assert_eq!(run.result.symbols[0].theory.len(), 32);
    assert_eq!(run.result.diagnostics.len(), 1);
    assert!(
        run.result.diagnostics[0].reason.contains("40 references")
            && run.result.diagnostics[0].reason.contains("first 32"),
        "unexpected reason: {}",
        run.result.diagnostics[0].reason
    );
    assert_eq!(
        run.reference_reads, 1,
        "a memoized reference must be read once per index"
    );
}

#[test]
fn reads_each_referenced_validation_file_once() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "tests/test_x.py", "def test_present():\n    pass\n");
    write(
        root,
        "mod.py",
        "def g():\n    \"\"\"Validation: tests/test_x.py::test_present\"\"\"\n\ndef h():\n    \"\"\"Validation: tests/test_x.py::test_present\"\"\"\n",
    );
    let run = index_plugin_with(root, Limits::default()).unwrap();
    assert_eq!(run.result.symbols.len(), 2);
    assert_eq!(
        run.reference_reads, 1,
        "one referenced file must be read once per index"
    );
}

#[test]
fn rejects_a_reference_that_escapes_through_a_directory_link() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("theory.md"), "# Outside\n").unwrap();
    create_directory_link(outside.path(), &root.join("escape"))
        .expect("failed to create the test directory link");
    write(root, "inside.md", "# Inside\n");
    write(
        root,
        "mod.py",
        "def f():\n    \"\"\"Doc.\n\n    Theory: escape/theory.md, inside.md\n    \"\"\"\n",
    );
    let result = index_plugin(root).unwrap();
    match &result.symbols[0].theory[0].status {
        LinkStatus::Unlinked(reason) => assert!(
            reason.contains("escapes the plugin directory"),
            "unexpected reason: {reason}"
        ),
        LinkStatus::Linked => {
            panic!("a reference that escapes through a link must not be linked")
        }
    }
    assert!(matches!(
        result.symbols[0].theory[1].status,
        LinkStatus::Linked
    ));
}

#[cfg(unix)]
#[test]
fn rejects_a_reference_that_escapes_through_a_file_link() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("theory.md"), "# Outside\n").unwrap();
    create_file_link(&outside.path().join("theory.md"), &root.join("linked.md"))
        .expect("failed to create the test file link");
    write(root, "inside.md", "# Inside\n");
    write(
        root,
        "mod.py",
        "def f():\n    \"\"\"Doc.\n\n    Theory: linked.md, inside.md\n    \"\"\"\n",
    );
    let result = index_plugin(root).unwrap();
    match &result.symbols[0].theory[0].status {
        LinkStatus::Unlinked(reason) => assert!(
            reason.contains("escapes the plugin directory"),
            "unexpected reason: {reason}"
        ),
        LinkStatus::Linked => {
            panic!("a reference that escapes through a link must not be linked")
        }
    }
    assert!(matches!(
        result.symbols[0].theory[1].status,
        LinkStatus::Linked
    ));
}

#[test]
fn skips_a_directory_link_named_like_a_source() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("target.py")).unwrap();
    create_directory_link(&root.join("target.py"), &root.join("linked.py"))
        .expect("failed to create the test directory link");
    write(root, "good.py", "def good():\n    pass\n");
    let result = index_plugin(root).unwrap();
    assert_eq!(result.symbols.len(), 1);
    assert_eq!(result.symbols[0].qualified_name, "good");
    assert_eq!(result.diagnostics.len(), 1);
    assert_eq!(result.diagnostics[0].path, "linked.py");
    assert!(
        result.diagnostics[0].reason.contains("not a regular file"),
        "unexpected reason: {}",
        result.diagnostics[0].reason
    );
}

#[test]
fn does_not_walk_a_directory_link_inside_the_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "real/source.py", "def f():\n    pass\n");
    create_directory_link(&root.join("real"), &root.join("alias"))
        .expect("failed to create the test directory link");
    let result = index_plugin(root).unwrap();
    assert_eq!(result.symbols.len(), 1);
    assert_eq!(result.symbols[0].relative_path, "real/source.py");
}

#[cfg(unix)]
#[test]
fn skips_a_fifo_named_like_a_source() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    create_fifo(&root.join("x.py")).expect("failed to create the test FIFO");
    write(root, "good.py", "def good():\n    pass\n");
    let result = index_with_timeout(root.to_path_buf()).expect("indexing a FIFO must not fail");
    assert_eq!(result.symbols.len(), 1);
    assert_eq!(result.symbols[0].qualified_name, "good");
    assert_eq!(result.diagnostics.len(), 1);
    assert_eq!(result.diagnostics[0].path, "x.py");
    assert!(
        result.diagnostics[0].reason.contains("not a regular file"),
        "unexpected reason: {}",
        result.diagnostics[0].reason
    );
}

#[cfg(unix)]
#[test]
fn rejects_a_theory_reference_to_a_fifo() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    create_fifo(&root.join("pipe.md")).expect("failed to create the test FIFO");
    write(
        root,
        "mod.py",
        "def f():\n    \"\"\"Doc.\n\n    Theory: pipe.md\n    \"\"\"\n",
    );
    let result =
        index_with_timeout(root.to_path_buf()).expect("indexing a FIFO reference must not fail");
    assert_eq!(result.symbols.len(), 1);
    match &result.symbols[0].theory[0].status {
        LinkStatus::Unlinked(reason) => assert!(
            reason.contains("not a regular file"),
            "unexpected reason: {reason}"
        ),
        LinkStatus::Linked => panic!("a FIFO reference must not be linked"),
    }
}

#[cfg(unix)]
#[test]
fn a_fifo_swapped_in_after_the_reference_check_does_not_block() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "pipe.md", "# Before the swap\n");
    write(
        root,
        "mod.py",
        "def f():\n    \"\"\"Theory: pipe.md\"\"\"\n",
    );
    let target = root.canonicalize().unwrap().join("pipe.md");
    let hook_target = target.clone();
    crate::walk::set_before_open_for_test(Some(Arc::new(move |path| {
        if path == hook_target.as_path() {
            fs::remove_file(path).unwrap();
            create_fifo(path).unwrap();
        }
    })));

    let result = index_with_timeout(root.to_path_buf());
    crate::walk::set_before_open_for_test(None);
    let result = result.expect("a FIFO swapped in before open must not block indexing");
    match &result.symbols[0].theory[0].status {
        LinkStatus::Unlinked(reason) => assert!(
            reason.contains("not a regular file"),
            "unexpected reason: {reason}"
        ),
        LinkStatus::Linked => panic!("a swapped-in FIFO must not be linked"),
    }
}

#[cfg(unix)]
#[test]
fn does_not_index_a_source_that_escapes_through_a_file_link() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("evil.py"), "def evil():\n    pass\n").unwrap();
    create_file_link(&outside.path().join("evil.py"), &root.join("alias.py"))
        .expect("failed to create the test file link");
    let result = index_plugin(root).unwrap();
    assert!(
        result.symbols.is_empty(),
        "escaped source was indexed: {:?}",
        result
            .symbols
            .iter()
            .map(|symbol| (&symbol.relative_path, &symbol.qualified_name))
            .collect::<Vec<_>>()
    );
}

#[cfg(unix)]
#[test]
fn deduplicates_a_file_reached_through_two_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "source.py", "def once():\n    pass\n");
    create_file_link(&root.join("source.py"), &root.join("alias.py"))
        .expect("failed to create the test file link");
    let result = index_plugin(root).unwrap();
    assert_eq!(result.symbols.len(), 1);
    assert_eq!(result.symbols[0].qualified_name, "once");
}

#[cfg(unix)]
#[test]
fn keeps_distinct_non_utf8_names_distinct() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(
        root.join(OsString::from_vec(b"name\xFF.py".to_vec())),
        "def first():\n    pass\n",
    )
    .unwrap();
    fs::write(
        root.join(OsString::from_vec(b"name\xFE.py".to_vec())),
        "def second():\n    pass\n",
    )
    .unwrap();
    // A literal `%FE` name must stay distinct from byte 0xFE, so `%` is
    // encoded as `%25` in reported paths.
    fs::write(root.join("name%FE.py"), "def third():\n    pass\n").unwrap();
    let result = index_plugin(root).unwrap();
    let mut paths: Vec<&str> = result
        .symbols
        .iter()
        .map(|symbol| symbol.relative_path.as_str())
        .collect();
    paths.sort_unstable();
    assert_eq!(paths, vec!["name%25FE.py", "name%FE.py", "name%FF.py"]);
}

fn contract_fixture() -> serde_json::Value {
    serde_json::from_str(crate::slug::CONTRACT_FIXTURE).unwrap()
}

fn contents_of<'a>(case: &'a serde_json::Value, path: &str) -> Option<&'a str> {
    case["contents"].get(path).and_then(|value| value.as_str())
}

fn write_contract_file(root: &Path, path: &str, contents: Option<&str>) {
    if let Some(contents) = contents {
        write(root, path, contents);
        return;
    }
    if path.to_ascii_lowercase().ends_with(".pdf") {
        // Invalid UTF-8 proves a PDF is never decoded as text: a reader
        // that opened it would report it as unreadable.
        let full = root.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, b"%PDF-1.4\n\xFF\xFE\x00").unwrap();
        return;
    }
    write(root, path, "# Heading\n");
}

fn assert_contract_case_links(case: &serde_json::Value, reference: &str, theory: bool) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for file in case["project_files"].as_array().unwrap() {
        let file = file.as_str().unwrap();
        write_contract_file(root, file, contents_of(case, file));
    }
    let label = if theory { "Theory" } else { "Validation" };
    write(
        root,
        "mod.py",
        &format!("def f():\n    \"\"\"Doc.\n\n    {label}: {reference}\n    \"\"\"\n"),
    );
    let run = index_plugin_with(root, Limits::default()).unwrap();
    assert_eq!(
        run.result.symbols.len(),
        1,
        "fixture `{}`",
        case["name"].as_str().unwrap()
    );
    let linked = if theory {
        matches!(run.result.symbols[0].theory[0].status, LinkStatus::Linked)
    } else {
        matches!(
            run.result.symbols[0].validation[0].status,
            LinkStatus::Linked
        )
    };
    assert_eq!(
        linked,
        case["linked"].as_bool().unwrap(),
        "fixture `{}`",
        case["name"].as_str().unwrap()
    );
    if let Some(reads) = case["reads"].as_array() {
        assert_eq!(
            run.reference_reads,
            reads.len(),
            "fixture `{}` reference reads",
            case["name"].as_str().unwrap()
        );
    }
}

#[test]
fn theory_references_match_the_shared_contract_fixtures() {
    let fixture = contract_fixture();
    let cases = fixture["theory_references"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        assert_contract_case_links(case, case["reference"].as_str().unwrap(), true);
    }
}

#[test]
fn validation_references_match_the_shared_contract_fixtures() {
    let fixture = contract_fixture();
    let cases = fixture["validation_references"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        assert_contract_case_links(case, case["reference"].as_str().unwrap(), false);
    }
}
