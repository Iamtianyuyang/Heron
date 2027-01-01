use super::*;

#[test]
fn filters_locations_to_code_roots_and_skips_tests_and_docs() {
    let sections = vec!["code".to_string(), "src/model.py".to_string()];
    assert!(path_in_roots("code/flash_attn/mha.py", &sections));
    assert!(path_in_roots("src/model.py", &sections));
    assert!(!path_in_roots("theory/notes.py", &sections));
    assert!(!path_in_roots("code2/file.py", &sections));
    assert!(is_test_path("code/tests/test_mha.py"));
    assert!(is_test_path("code/mha_test.py"));
    assert!(is_test_path("frontend/src/a.test.ts"));
    assert!(!is_test_path("code/mha.py"));

    let columns: Vec<String> = ["qn", "label", "file", "lines", "rank"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let row = json!([
        "proj.code.mha.FlashSelfAttention.forward",
        "Method",
        "code/mha.py",
        "83-130",
        -3.5
    ]);
    let mut parsed = location_from_row(&row, &columns, &sections, "graph").unwrap();
    parsed.score = 10.0;
    assert_eq!(parsed.path, "code/mha.py");
    assert_eq!(parsed.symbol, "forward");
    assert_eq!(parsed.kind, "method");
    assert_eq!(parsed.start_line, 83);
    assert_eq!(parsed.end_line, 130);
    assert!(parsed.reason.contains("图检索"));
    let test_row = json!([
        "proj.code.tests.test_mha.forward",
        "Function",
        "code/tests/test_mha.py",
        "1-2",
        -1.0
    ]);
    assert!(location_from_row(&test_row, &columns, &sections, "graph").is_none());
    let doc_row = json!([
        "proj.theory.notes.Section",
        "Section",
        "theory/notes.md",
        "1-2",
        -1.0
    ]);
    assert!(location_from_row(&doc_row, &columns, &sections, "graph").is_none());
}

#[test]
fn merges_duplicate_ranges_and_keeps_better_score() {
    let mut candidates = vec![location("code/a.py", 1, 9, "first", 10.0)];
    merge_location(&mut candidates, location("code/a.py", 1, 9, "first", 5.0));
    let mut duplicate = location("code/a.py", 1, 9, "first", 12.0);
    duplicate.reason = "codebase-memory-mcp · 源码命中 term".into();
    merge_location(&mut candidates, duplicate);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].score, 12.0);
    assert!(candidates[0].reason.contains("源码命中 term"));
}

#[test]
fn extracts_preferred_literal_terms() {
    assert_eq!(
        search_terms("p_sample_loop predicts noise with FlashSelfAttention"),
        vec![
            "FlashSelfAttention".to_string(),
            "p_sample_loop".to_string()
        ]
    );
    assert_eq!(
        search_terms("softmax scaling in attention"),
        vec!["attention".to_string(), "softmax".to_string()]
    );
    assert!(search_terms("推导这段原理的公式").is_empty());
    assert_eq!(
        encode_cbm_relative_path("code/100%.py").as_deref(),
        Some("code/100%25.py")
    );
    assert!(encode_cbm_relative_path("code/../secret.py").is_none());
}

#[test]
fn reads_code_roots_from_project_manifest_with_default() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("project.yaml"),
        "schema_version: \"0.1\"\nname: Demo\ncode_roots:\n  - src\n  - model.py\n",
    )
    .unwrap();
    assert_eq!(
        project_code_roots(directory.path()),
        vec!["src".to_string(), "model.py".to_string()]
    );
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(project_code_roots(empty.path()), vec!["code".to_string()]);
}

#[test]
fn normalizes_windows_verbatim_and_trailing_separators() {
    let key = root_key(Path::new(r"\\?\C:\Work\Demo\"));
    let expected = if cfg!(windows) {
        "c:/work/demo"
    } else {
        "C:/Work/Demo"
    };
    assert_eq!(key, expected);
    assert_eq!(repo_path(Path::new(r"\\?\C:\Work\Demo")), "C:/Work/Demo");
    assert!(same_root_text(
        Path::new(r"\\?\C:\Work\Demo"),
        "C:/Work/Demo"
    ));
}
