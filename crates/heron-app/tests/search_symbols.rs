use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use heron_app::{search_project_symbols, search_regions, AppError, RegionSearchHit};
use heron_domain::links::{QuoteAnchor, Region, RegionKind, Review, Source, TheoryRange};
use tempfile::tempdir;

fn write(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn region(id: &str, label: &str, summary: &str, quote: &str, path: &str, muted: bool) -> Region {
    let start = QuoteAnchor {
        text: quote.to_string(),
        prefix: String::new(),
        suffix: String::new(),
        ordinal: 1,
        hash: String::new(),
    };
    Region {
        id: id.to_string(),
        parent_id: None,
        theory: TheoryRange {
            path: path.to_string(),
            heading: Vec::new(),
            start: start.clone(),
            end: start,
            area: None,
        },
        kind: RegionKind::Definition,
        label: label.to_string(),
        summary: summary.to_string(),
        source: Source::User,
        review: Review::Confirmed,
        muted,
        color: None,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

#[test]
fn project_symbol_search_indexes_python_c_cpp_and_cuda_with_ranking() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "src/model.py",
        "class Model:\n    def forward(self):\n        return 1\n\ndef train_loop():\n    pass\n",
    );
    write(
        root,
        "src/attention.cu",
        "__global__ void softmax_kernel(float *x) {\n    x[0] = 0;\n}\n",
    );
    write(
        root,
        "src/helper.cpp",
        "int forward_helper(int x) {\n    return x;\n}\n",
    );
    write(
        root,
        "src/legacy.c",
        "int reset_kernel(void) {\n    return 0;\n}\n",
    );
    write(
        root,
        "experiments/eval.py",
        "def forward_experiment():\n    pass\n",
    );
    write(
        root,
        "tests/test_model.py",
        "def test_forward():\n    pass\n",
    );
    write(
        root,
        "node_modules/pkg.py",
        "def forward_vendor():\n    pass\n",
    );
    write(root, "target/out.py", "def forward_build():\n    pass\n");

    let forward = search_project_symbols(root, "forward", None).unwrap();
    assert!(forward.errors.is_empty(), "{:?}", forward.errors);
    assert!(forward.diagnostics.is_empty(), "{:?}", forward.diagnostics);
    let paths = forward
        .symbols
        .iter()
        .map(|symbol| symbol.path.as_str())
        .collect::<Vec<_>>();
    assert_eq!(paths, ["src/model.py", "src/helper.cpp"]);
    assert_eq!(forward.symbols[0].qualified_name, "Model.forward");
    assert_eq!(forward.symbols[0].name, "forward");
    assert_eq!(forward.symbols[0].line, 2);
    assert_eq!(forward.symbols[0].language, "Python");
    assert_eq!(forward.symbols[1].name, "forward_helper");
    assert_eq!(forward.symbols[1].language, "C++");
    assert!(forward.scanned >= 5);
    assert!(!forward.truncated);

    let softmax = search_project_symbols(root, "SOFTMAX", None).unwrap();
    assert_eq!(softmax.symbols.len(), 1);
    assert_eq!(softmax.symbols[0].path, "src/attention.cu");
    assert_eq!(softmax.symbols[0].line, 1);
    assert_eq!(softmax.symbols[0].language, "CUDA");

    let reset = search_project_symbols(root, "reset", None).unwrap();
    assert_eq!(reset.symbols[0].path, "src/legacy.c");
    assert_eq!(reset.symbols[0].language, "C");

    let all = search_project_symbols(root, "  ", None).unwrap();
    assert!(all
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "train_loop"));
    assert!(all.symbols.iter().all(|symbol| {
        !symbol.path.starts_with("experiments/")
            && !symbol.path.starts_with("node_modules/")
            && !symbol.path.starts_with("target/")
            && !symbol.path.starts_with("tests/")
    }));

    let limited = search_project_symbols(root, "forward", Some(1)).unwrap();
    assert_eq!(limited.symbols.len(), 1);
    assert!(limited.truncated);
    let no_match = search_project_symbols(root, "zzzz", Some(1)).unwrap();
    assert!(no_match.symbols.is_empty());
    assert!(!no_match.truncated);

    assert!(matches!(
        search_project_symbols(root, &"ab".repeat(101), None),
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        search_project_symbols(&root.join("missing"), "forward", None),
        Err(AppError::Validation(_))
    ));
}

#[test]
fn symbol_search_refreshes_after_edits_and_never_writes_project_files() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    write(root, "src/flow.py", "def ancient():\n    pass\n");
    write(root, "theory/links.yaml", "sentinel: keep-me\n");
    let source_before = fs::read(root.join("src/flow.py")).unwrap();
    let yaml_before = fs::read(root.join("theory/links.yaml")).unwrap();

    let first = search_project_symbols(root, "ancient", None).unwrap();
    assert_eq!(first.symbols.len(), 1);
    assert_eq!(first.symbols[0].line, 1);
    assert_eq!(fs::read(root.join("src/flow.py")).unwrap(), source_before);
    assert_eq!(
        fs::read(root.join("theory/links.yaml")).unwrap(),
        yaml_before
    );

    let replacement =
        "def modern_name():\n    return 42\n# a changed size reliably changes the cache signature\n";
    write(root, "src/flow.py", replacement);
    let second = search_project_symbols(root, "ancient", None).unwrap();
    assert!(second.symbols.is_empty());
    let third = search_project_symbols(root, "modern", None).unwrap();
    assert_eq!(third.symbols.len(), 1);
    assert_eq!(third.symbols[0].qualified_name, "modern_name");
    assert_eq!(
        fs::read(root.join("src/flow.py")).unwrap(),
        replacement.as_bytes()
    );
    assert_eq!(
        fs::read(root.join("theory/links.yaml")).unwrap(),
        yaml_before
    );

    let files = walk_relative(root);
    assert_eq!(
        files,
        BTreeSet::from(["src/flow.py".to_string(), "theory/links.yaml".to_string()])
    );

    let other = tempdir().unwrap();
    write(
        other.path(),
        "src/other.py",
        "def modern_elsewhere():\n    pass\n",
    );
    let other_result = search_project_symbols(other.path(), "modern", None).unwrap();
    assert_eq!(other_result.symbols.len(), 1);
    assert_eq!(other_result.symbols[0].path, "src/other.py");
}

#[test]
fn region_search_ranks_fields_and_skips_muted_and_experiments() {
    let regions = vec![
        region(
            "quote",
            "Zeta",
            "",
            "attention appears in this quote",
            "theory/quote.md",
            false,
        ),
        region(
            "summary",
            "Zeta summary",
            "attention appears in this summary",
            "unrelated quote",
            "theory/summary.md",
            false,
        ),
        region(
            "label",
            "Attention core",
            "unrelated summary",
            "unrelated quote",
            "theory/label.md",
            false,
        ),
        region("muted", "Attention muted", "", "", "theory/muted.md", true),
        region(
            "experiment",
            "Attention experiment",
            "",
            "",
            "experiments/attention.md",
            false,
        ),
        region(
            "unmatched",
            "Elsewhere",
            "",
            "other text",
            "theory/other.md",
            false,
        ),
    ];

    let found = search_regions(&regions, "ATTENTION", None).unwrap();
    let ids = found
        .iter()
        .map(|hit| hit.region_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["label", "summary", "quote"]);
    assert!(found.iter().all(|hit| hit.region_id != "muted"));
    assert!(found.iter().all(|hit| hit.region_id != "experiment"));
    assert_eq!(found[0].path, "theory/label.md");
    assert_eq!(found[1].summary, "attention appears in this summary");
    assert_eq!(found[2].quote, "attention appears in this quote");

    let limited: Vec<RegionSearchHit> = search_regions(&regions, "attention", Some(1)).unwrap();
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].region_id, "label");
    assert!(search_regions(&regions, "  ", None).unwrap().is_empty());
    assert!(matches!(
        search_regions(&regions, &"ab".repeat(101), None),
        Err(AppError::Validation(_))
    ));
}

fn walk_relative(root: &Path) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                stack.push(path);
            } else {
                files.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    files
}
