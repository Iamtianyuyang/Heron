use super::*;

#[test]
fn prepares_indexes_waits_and_maps_outline() {
    let fixture = Fixture::new(json!({
        "indexed_name": "heron-test",
        "stale_paths": ["code/changed.py"],
        "new_paths": ["code/new.py"],
        "excluded_paths": ["code/excluded.py"],
        "missing_paths": ["code/missing.py"],
        "outlines": {
            "code/demo.py": {
                "cols": ["name", "label", "lines", "qn"],
                "rows": [
                    ["get_alibi_slopes", "Function", "37-50", "p.code.demo.get_alibi_slopes"],
                    ["FlashSelfAttention", "Class", "53-130", "p.code.demo.FlashSelfAttention"],
                    ["forward", "Method", "83-130", "p.code.demo.FlashSelfAttention.forward"]
                ],
                "total": 3
            },
            "code/changed.py": {
                "cols": ["name", "label", "lines", "qn"],
                "rows": [["renamed", "Function", "1-2", "p.code.changed.renamed"]],
                "total": 1
            }
        }
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let status = memory.prepare(Some(&fixture.root));
    assert!(status.available);
    assert!(status.indexing);
    assert!(!status.indexed);
    assert_eq!(status.version.as_deref(), Some("0.0-test"));

    let outline = memory.outline(&fixture.root, "code/demo.py").unwrap();
    assert!(!outline.truncated);
    type OutlineShape<'a> = (&'a str, &'a str, u32, u32, u32, Option<&'a str>);
    let shape: Vec<OutlineShape<'_>> = outline
        .symbols
        .iter()
        .map(|symbol| {
            (
                symbol.name.as_str(),
                symbol.kind.as_str(),
                symbol.line,
                symbol.end_line,
                symbol.depth,
                symbol.parent.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        vec![
            ("get_alibi_slopes", "function", 37, 50, 0, None),
            ("FlashSelfAttention", "class", 53, 130, 0, None),
            ("forward", "method", 83, 130, 1, Some("FlashSelfAttention")),
        ]
    );

    let ready = memory.prepare(Some(&fixture.root));
    assert!(ready.indexed);
    assert!(!ready.indexing);
    assert_eq!(ready.project.as_deref(), Some("heron-test"));

    let changed = memory.outline(&fixture.root, "code/changed.py").unwrap();
    assert_eq!(changed.symbols[0].name, "renamed");
    let new_file = memory.outline(&fixture.root, "code/new.py").unwrap();
    assert!(new_file.symbols.is_empty());
    assert!(memory.outline(&fixture.root, "code/excluded.py").is_err());
    assert!(memory.outline(&fixture.root, "code/missing.py").is_err());
    assert!(memory
        .outline(&fixture.root, ".heron-ref/code/a.py")
        .is_err());
    assert!(memory.outline(&fixture.root, "../escape.py").is_err());

    let entries = fixture.entries();
    let async_starts = entries
        .iter()
        .filter(|entry| {
            entry["event"] == "tool"
                && entry["name"] == "index_repository"
                && entry["args"].get("async") == Some(&Value::Bool(true))
        })
        .count();
    // prepare once, then one refresh for the changed file and one for the
    // new file; excluded and missing files never start an index.
    assert_eq!(async_starts, 3);
    let coverage_calls = entries
        .iter()
        .filter(|entry| entry["event"] == "tool" && entry["name"] == "check_index_coverage")
        .count();
    assert!(coverage_calls >= 5);

    memory.stop();
    drop(memory);
    // Keep the temp directory alive until here; the child held it as cwd.
    let _ = &fixture.directory;
}

#[test]
fn reuses_existing_index_from_list_projects() {
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "outlines": {
            "code/a.py": {
                "cols": ["name", "label", "lines", "qn"],
                "rows": [["run", "Function", "1-2", "p.code.a.run"]],
                "total": 1
            }
        }
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let outline = memory.outline(&fixture.root, "code/a.py").unwrap();
    assert_eq!(outline.symbols[0].name, "run");
    let entries = fixture.entries();
    assert!(!entries.iter().any(|entry| {
        entry["event"] == "tool"
            && entry["name"] == "index_repository"
            && entry["args"].get("status") != Some(&Value::Bool(true))
    }));
    let outline_call = entries
        .iter()
        .find(|entry| entry["event"] == "tool" && entry["name"] == "get_file_outline")
        .unwrap();
    assert_eq!(outline_call["args"]["project"], "existing-index");
}

#[test]
fn locate_merges_graph_and_text_matches_within_code_roots() {
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "graph": {
            "cols": ["qn", "label", "file", "lines", "rank"],
            "rows": [
                ["p.code.mha.FlashSelfAttention.forward", "Method", "code/mha.py", "83-130", -16.8],
                ["p.theory.notes.Section", "Section", "theory/notes.md", "1-2", -15.0],
                ["p.code.tests.test_mha.forward", "Function", "code/tests/test_mha.py", "1-2", -14.0],
                ["p.code.other.Softmax.scale", "Function", "code/other.py", "7-9", -13.0]
            ]
        },
        "code": {
            "softmax": {
                "cols": ["qn", "label", "file", "lines", "matches"],
                "rows": [
                    ["p.code.mha.FlashSelfAttention.forward", "Method", "code/mha.py", "83-130", [90]],
                    ["p.code.other.new_helper", "Function", "code/other.py", "20-30", [25]]
                ]
            },
            "scaling": {
                "cols": ["qn", "label", "file", "lines", "matches"],
                "rows": [["p.code.other.new_helper", "Function", "code/other.py", "20-30", [26]]]
            }
        }
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let locations = memory
        .locate(
            &fixture.root,
            "softmax scaling in FlashSelfAttention",
            Some(5),
        )
        .unwrap();
    let shape: Vec<(&str, &str, u32, u32)> = locations
        .iter()
        .map(|item| {
            (
                item.path.as_str(),
                item.symbol.as_str(),
                item.start_line,
                item.end_line,
            )
        })
        .collect();
    assert_eq!(
        shape,
        vec![
            ("code/mha.py", "forward", 83, 130),
            ("code/other.py", "scale", 7, 9),
            ("code/other.py", "new_helper", 20, 30),
        ]
    );
    assert!(locations[0].reason.contains("图检索"));
    assert!(locations[0].reason.contains("源码命中"));
    assert!(locations
        .iter()
        .all(|item| !item.path.starts_with("theory/")));
    assert!(locations.iter().all(|item| !item.path.contains("tests/")));
}
