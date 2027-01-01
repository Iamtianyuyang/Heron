use super::*;
use std::cell::RefCell;
use std::rc::Rc;

const CONTRACT_FIXTURE: &str = include_str!("../../../../tests/fixtures/reference-contract.json");

struct TestReader {
    files: HashSet<String>,
    contents: HashMap<String, String>,
    reads: Rc<RefCell<Vec<String>>>,
}

impl FileSource for TestReader {
    fn exists(&self, path: &str) -> bool {
        self.files.contains(path)
    }

    fn read(&mut self, path: &str) -> Result<String, String> {
        self.reads.borrow_mut().push(path.to_string());
        self.contents
            .get(path)
            .cloned()
            .ok_or_else(|| format!("文件不存在: {path}"))
    }
}

fn reader_for_case(case: &serde_json::Value) -> (TestReader, Rc<RefCell<Vec<String>>>) {
    let files = case["project_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    let contents = case
        .get("contents")
        .and_then(serde_json::Value::as_object)
        .map(|object| {
            object
                .iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default();
    let reads = Rc::new(RefCell::new(Vec::new()));
    (
        TestReader {
            files,
            contents,
            reads: Rc::clone(&reads),
        },
        reads,
    )
}

fn state_name(state: LinkState) -> &'static str {
    match state {
        LinkState::Resolved => "resolved",
        LinkState::MissingFile => "missing-file",
        LinkState::MissingAnchor => "missing-anchor",
        LinkState::MissingTest => "missing-test",
        LinkState::Unsafe => "unsafe",
    }
}

#[test]
fn theory_reference_contract_matches_shared_fixture() {
    let fixture: serde_json::Value = serde_json::from_str(CONTRACT_FIXTURE).unwrap();
    let cases = fixture["theory_references"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let reference = case["reference"].as_str().unwrap();
        let (mut reader, reads) = reader_for_case(case);
        let resolved = resolve_theory_reference(reference, &mut reader);
        assert_eq!(
            state_name(resolved.state),
            case["state"].as_str().unwrap(),
            "fixture `{name}`"
        );
        assert_eq!(
            resolved.state == LinkState::Resolved,
            case["linked"].as_bool().unwrap(),
            "fixture `{name}`"
        );
        if let Some(expected) = case.get("reads").and_then(serde_json::Value::as_array) {
            let expected = expected
                .iter()
                .map(|value| value.as_str().unwrap().to_string())
                .collect::<Vec<_>>();
            assert_eq!(&*reads.borrow(), &expected, "fixture `{name}`");
        }
        if reference.contains(".pdf") {
            assert_eq!(resolved.title, None, "fixture `{name}`");
            assert!(reads.borrow().is_empty(), "fixture `{name}`");
        }
    }
}

#[test]
fn validation_reference_contract_matches_shared_fixture() {
    let fixture: serde_json::Value = serde_json::from_str(CONTRACT_FIXTURE).unwrap();
    let cases = fixture["validation_references"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let reference = case["reference"].as_str().unwrap();
        let (mut reader, reads) = reader_for_case(case);
        let resolved = resolve_validation_reference(reference, &mut reader);
        assert_eq!(
            state_name(resolved.state),
            case["state"].as_str().unwrap(),
            "fixture `{name}`"
        );
        assert_eq!(
            resolved.state == LinkState::Resolved,
            case["linked"].as_bool().unwrap(),
            "fixture `{name}`"
        );
        if let Some(expected) = case.get("reads").and_then(serde_json::Value::as_array) {
            let expected = expected
                .iter()
                .map(|value| value.as_str().unwrap().to_string())
                .collect::<Vec<_>>();
            assert_eq!(&*reads.borrow(), &expected, "fixture `{name}`");
        }
        assert_eq!(
            resolved.line,
            case.get("line")
                .and_then(serde_json::Value::as_u64)
                .map(|value| value as u32),
            "fixture `{name}`"
        );
    }
}

#[test]
fn normalizes_and_rejects_project_paths() {
    assert_eq!(normalize_project_path("theory\\notes.md"), None);
    assert_eq!(normalize_project_path("../outside.md"), None);
    assert_eq!(normalize_project_path("/theory/notes.md"), None);
    assert_eq!(normalize_project_path("C:/theory/notes.md"), None);
    assert_eq!(normalize_project_path("a\0b.md"), None);
    assert_eq!(
        normalize_project_path("./theory//notes.md"),
        Some("theory/notes.md".to_string())
    );
}

#[test]
fn parses_python_interfaces_and_docstrings() {
    let source = r#""""Module summary."""

def solve(
    x: int,
    y: float = 1.0,
    *,
    flag: bool = False,
    **options: str,
) -> dict[str, int]:
    """Solve the model.

    More detail here.

    Theory: theory/a.md#method, papers/paper.pdf
    Validation: code/tests/test_model.py::test_solve
    """
    def nested():
        pass
    return {}

class Model:
    """Model docs."""

    def __init__(self, n: int):
        self.n = n

    async def forward(self, x, *, scale=1):
        """Forward pass.

        Validation: code/tests/test_model.py::test_forward
        """
        return x

def _hidden():
    """Hidden."""
"#;
    let parsed = parse_python_module(source);
    assert_eq!(parsed.summary, "Module summary.");
    let names = parsed
        .interfaces
        .iter()
        .map(|item| item.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        vec!["solve", "Model.__init__", "Model.forward", "_hidden"]
    );
    let solve = &parsed.interfaces[0];
    assert_eq!(solve.line, 3);
    assert_eq!(
        solve.signature,
        "(x: int, y: float = 1.0, *, flag: bool = False, **options: str,) -> dict[str, int]"
    );
    assert_eq!(
        solve
            .parameters
            .iter()
            .map(|item| item.kind)
            .collect::<Vec<_>>(),
        vec![
            ParameterKind::Positional,
            ParameterKind::Positional,
            ParameterKind::KeywordOnly,
            ParameterKind::KeywordVariadic
        ]
    );
    assert_eq!(solve.theory, vec!["theory/a.md#method", "papers/paper.pdf"]);
    assert_eq!(
        solve.validation,
        vec!["code/tests/test_model.py::test_solve"]
    );
    assert_eq!(solve.summary, "Solve the model.");
    let init = &parsed.interfaces[1];
    assert_eq!(init.signature, "(n: int)");
    assert_eq!(init.parameters.len(), 1);
    assert_eq!(init.parameters[0].name, "n");
    assert!(init.is_method);
    let forward = &parsed.interfaces[2];
    assert_eq!(forward.signature, "(x, *, scale=1)");
    assert!(forward.is_public);
    assert!(!parsed.interfaces[3].is_public);
}

#[test]
fn cleans_docstrings_and_parses_parameter_edges() {
    assert_eq!(
        clean_docstring("\r\n\tFirst  \r\n\r\n\t\tSecond\tline\r\n"),
        "First\n\nSecond    line"
    );
    assert_eq!(
        doc_summary("One   line\ncontinued\n\nSecond"),
        "One line continued"
    );
    let params = parse_parameters("a, /, b: int = 2, *args: str, c=fn(1, 2), **kwargs");
    assert_eq!(params.len(), 5);
    assert_eq!(params[0].name, "a");
    assert!(params[0].required);
    assert_eq!(params[1].default_value.as_deref(), Some("2"));
    assert!(!params[1].required);
    assert_eq!(params[2].kind, ParameterKind::Variadic);
    assert!(!params[2].required);
    assert_eq!(params[3].kind, ParameterKind::KeywordOnly);
    assert_eq!(params[3].default_value.as_deref(), Some("fn(1, 2)"));
    assert_eq!(params[4].kind, ParameterKind::KeywordVariadic);
}

#[test]
fn function_definition_line_ignores_strings_comments_and_aliases() {
    let source = "TEXT = \"\"\"\ndef test_fake():\n    pass\n\"\"\"\n# def test_comment():\n@decorator\ndef test_real():\n    def test_nested():\n        pass\n    return test_nested\ntest_alias = test_real\n";
    assert_eq!(function_definition_line(source, "test_real"), Some(7));
    assert_eq!(function_definition_line(source, "test_nested"), Some(8));
    assert_eq!(function_definition_line(source, "test_fake"), None);
    assert_eq!(function_definition_line(source, "test_comment"), None);
    assert_eq!(function_definition_line(source, "test_alias"), None);
    assert_eq!(function_definition_line(source, " test_real"), None);
    assert_eq!(
        function_definition_line("def 模型验证():\n    pass\n", "模型验证"),
        Some(1)
    );
}

#[test]
fn caps_symbol_and_module_references_and_reports_surplus_once() {
    let total = 10_000usize;
    let mut source = String::from("\"\"\"Capped module.\"\"\"\n\ndef solve():\n    \"\"\"Solve.\n");
    for index in 0..total {
        source.push_str(&format!("    Theory: theory/t{index}.md\n"));
    }
    source.push_str("    \"\"\"\n    return 1\n");
    let mut entries = vec![AlgorithmTreeEntry::file("code/solve.py", Some(10))];
    for index in 0..total {
        entries.push(AlgorithmTreeEntry::file(
            format!("theory/t{index}.md"),
            Some(10),
        ));
    }
    let mut reads = Vec::new();
    let index =
        build_algorithm_index_from_entries(&entries, &AlgorithmIndexOptions::default(), |path| {
            reads.push(path.to_string());
            if path == "code/solve.py" {
                Ok(source.clone())
            } else {
                Ok("# Heading\n".to_string())
            }
        });
    assert_eq!(index.modules.len(), 1);
    assert_eq!(index.modules[0].theory.len(), MAX_REFERENCES_PER_SYMBOL);
    assert_eq!(
        reads
            .iter()
            .filter(|path| path.starts_with("theory/"))
            .count(),
        MAX_REFERENCES_PER_SYMBOL
    );
    assert_eq!(index.notices.len(), 1);
    assert!(index.notices[0].contains(&(total - MAX_REFERENCES_PER_SYMBOL).to_string()));

    let per_function = vec![2usize; 100];
    let mut source = String::from("\"\"\"Capped module.\"\"\"\n");
    let mut entries = vec![AlgorithmTreeEntry::file("code/solve.py", Some(10))];
    for (function, count) in per_function.iter().enumerate() {
        source.push_str(&format!("\ndef solve_{function}():\n    \"\"\"Solve.\n"));
        for reference in 0..*count {
            source.push_str(&format!("    Theory: theory/t{function}_{reference}.md\n"));
            entries.push(AlgorithmTreeEntry::file(
                format!("theory/t{function}_{reference}.md"),
                Some(10),
            ));
        }
        source.push_str("    \"\"\"\n    return 1\n");
    }
    let mut reads = Vec::new();
    let index =
        build_algorithm_index_from_entries(&entries, &AlgorithmIndexOptions::default(), |path| {
            reads.push(path.to_string());
            if path == "code/solve.py" {
                Ok(source.clone())
            } else {
                Ok("# Heading\n".to_string())
            }
        });
    assert_eq!(index.modules[0].theory.len(), MAX_REFERENCES_PER_MODULE);
    assert_eq!(
        reads
            .iter()
            .filter(|path| path.starts_with("theory/"))
            .count(),
        MAX_REFERENCES_PER_MODULE
    );
    assert!(index.notices[0].contains("168"));
}

#[test]
fn indexes_roots_modules_unregistered_files_and_statuses() {
    let module = [
        "\"\"\"Module.\"\"\"",
        "def solve():",
        "    \"\"\"Solve.",
        "    Theory: theory/present.md",
        "    Theory: theory/absent.md",
        "    Validation: code/tests/test_ok.py::test_ok",
        "    \"\"\"",
        "    return 1",
    ]
    .join("\n");
    let entries = vec![
        AlgorithmTreeEntry::file("src/model.py", Some(100)),
        AlgorithmTreeEntry::file("code/legacy.py", Some(50)),
        AlgorithmTreeEntry::file("src/tests/test_model.py", Some(50)),
        AlgorithmTreeEntry::file("src/__init__.py", Some(2)),
        AlgorithmTreeEntry::file("src/notes.txt", Some(5)),
        AlgorithmTreeEntry::file("src/image.png", Some(5)),
        AlgorithmTreeEntry::file("theory/present.md", Some(10)),
        AlgorithmTreeEntry::file("code/tests/test_ok.py", Some(10)),
    ];
    let mut reads = Vec::new();
    let index = build_algorithm_index_from_entries(
        &entries,
        &AlgorithmIndexOptions {
            max_files: None,
            code_roots: Some(vec!["./src/".to_string()]),
        },
        |path| {
            reads.push(path.to_string());
            match path {
                "src/model.py" => Ok(module.clone()),
                "theory/present.md" => Ok("# Present\n".to_string()),
                "code/tests/test_ok.py" => Ok("def test_ok():\n    pass\n".to_string()),
                _ => Err(format!("unexpected read: {path}")),
            }
        },
    );
    assert_eq!(
        index
            .modules
            .iter()
            .map(|item| item.path.as_str())
            .collect::<Vec<_>>(),
        vec!["src/model.py"]
    );
    assert_eq!(index.modules[0].status, ModuleStatus::Partial);
    assert_eq!(index.modules[0].theory[0].state, LinkState::Resolved);
    assert_eq!(index.modules[0].theory[1].state, LinkState::MissingFile);
    assert_eq!(index.modules[0].validation[0].state, LinkState::Resolved);
    assert_eq!(index.modules[0].theory_title.as_deref(), Some("Present"));
    assert_eq!(index.modules[0].summary, "Module.");
    assert_eq!(index.modules[0].line_count, 8);
    assert_eq!(index.unregistered_total, 2);
    assert_eq!(index.unregistered[0].path, "src/__init__.py");
    assert_eq!(index.unregistered[1].path, "src/notes.txt");
    assert_eq!(
        reads,
        vec!["src/model.py", "theory/present.md", "code/tests/test_ok.py"]
    );
    assert_eq!(index.counts.partial, 1);
    assert_eq!(index.counts.unregistered, 2);
}

#[test]
fn applies_module_limit_and_unreadable_modules() {
    let entries = (0..3)
        .map(|index| AlgorithmTreeEntry::file(format!("code/m{index}.py"), Some(10)))
        .collect::<Vec<_>>();
    let index = build_algorithm_index_from_entries(
        &entries,
        &AlgorithmIndexOptions {
            max_files: Some(2),
            code_roots: None,
        },
        |path| {
            if path == "code/m0.py" {
                Err("无法解码".to_string())
            } else {
                Ok("def solve():\n    return 1\n".to_string())
            }
        },
    );
    assert_eq!(index.modules.len(), 2);
    assert_eq!(index.truncated_files, 1);
    assert_eq!(index.modules[0].status, ModuleStatus::Unreadable);
    assert_eq!(index.modules[0].error.as_deref(), Some("无法解码"));
    assert_eq!(index.modules[1].status, ModuleStatus::Pending);
    assert_eq!(index.counts.unreadable, 1);
    assert_eq!(index.counts.pending, 1);
}

#[test]
fn filters_and_searches_modules_like_the_surface() {
    let entries = vec![
        AlgorithmTreeEntry::file("code/alpha.py", Some(10)),
        AlgorithmTreeEntry::file("code/beta.py", Some(10)),
        AlgorithmTreeEntry::file("code/gamma.py", Some(10)),
        AlgorithmTreeEntry::file("theory/a.md", Some(10)),
        AlgorithmTreeEntry::file("code/tests/test_a.py", Some(10)),
    ];
    let index = build_algorithm_index_from_entries(
        &entries,
        &AlgorithmIndexOptions::default(),
        |path| {
            match path {
            "code/alpha.py" => Ok(
                "def solve():\n    \"\"\"Alpha solver.\n    Theory: theory/a.md\n    Validation: code/tests/test_a.py::test_a\n    \"\"\"\n    return 1\n"
                    .to_string(),
            ),
            "code/beta.py" => Ok(
                "def prepare():\n    \"\"\"Beta prep.\n    Theory: theory/a.md\n    \"\"\"\n    return 1\n"
                    .to_string(),
            ),
            "code/gamma.py" => Ok("def helper():\n    return 1\n".to_string()),
            "theory/a.md" => Ok("# Alpha theory\n".to_string()),
            "code/tests/test_a.py" => Ok("def test_a():\n    pass\n".to_string()),
            _ => Err(format!("unexpected read: {path}")),
        }
        },
    );
    assert_eq!(index.counts.linked, 1);
    assert_eq!(index.counts.partial, 1);
    assert_eq!(index.counts.pending, 1);
    assert_eq!(
        filter_modules(&index.modules, "", AlgorithmStatusFilter::Linked).len(),
        1
    );
    assert_eq!(
        filter_modules(&index.modules, "", AlgorithmStatusFilter::Attention).len(),
        2
    );
    assert_eq!(
        filter_modules(&index.modules, "prepare", AlgorithmStatusFilter::All)
            .first()
            .map(|module| module.path.as_str()),
        Some("code/beta.py")
    );
    assert_eq!(
        filter_modules(&index.modules, "alpha theory", AlgorithmStatusFilter::All)
            .first()
            .map(|module| module.path.as_str()),
        Some("code/alpha.py")
    );
}

#[test]
fn markdown_title_matches_legacy_heading_rules() {
    assert_eq!(
        markdown_title("## Fallback\n# **Real** [Title](https://example.com)\n"),
        Some("Real Title".to_string())
    );
    assert_eq!(
        markdown_title("## `foo_bar()` setup ##\n"),
        Some("foobar() setup".to_string())
    );
    assert_eq!(markdown_title("No headings"), None);
}

#[test]
fn candidate_terms_fold_plurals_camel_case_and_stopwords() {
    assert_eq!(
        candidate_terms("Data: trainDDPM inputs, models and results"),
        vec!["train", "ddpm", "input"]
    );
}

#[test]
fn suggest_code_candidates_filters_tests_private_methods_and_explains_hits() {
    let files = [
        (
            "code/solver.py",
            r#""""Noise scheduler helpers."""

def _private_noise_scheduler():
    """Noise scheduler should stay hidden."""
    return 1

def noise_scheduler():
    """Reverse the noise scheduler with cosine updates."""
    return 2

class Trainer:
    def train_noise(self):
        """Train the noise model with scheduler updates."""
        return 3
"#,
        ),
        (
            "code/tests/test_solver.py",
            "def noise_scheduler():\n    \"\"\"Test noise scheduler.\"\"\"\n    return 0\n",
        ),
    ];
    let candidates = suggest_code_candidates("reverse noise scheduler cosine", &files, 5);
    assert_eq!(
        candidates
            .iter()
            .map(|candidate| candidate.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["noise_scheduler", "Trainer.train_noise"]
    );
    assert_eq!(candidates[0].path, "code/solver.py");
    assert_eq!(candidates[0].start, 7);
    assert_eq!(candidates[0].end, 10);
    assert!(candidates[0].reason.contains("名称: noise, scheduler"));
    assert!(candidates[0]
        .reason
        .contains("文档: reverse, noise, scheduler"));
    assert!(candidates[1].is_method);
    assert!(suggest_code_candidates("noise", &files, 0).is_empty());
    assert!(suggest_code_candidates("the and with", &files, 5).is_empty());
}

#[test]
fn suggest_index_candidates_matches_raw_source_ranking() {
    let files = [(
        "code/solver.py",
        r#""""Noise scheduler helpers."""

def noise_scheduler():
    """Reverse the noise scheduler with cosine updates."""
    return 2

class Trainer:
    def train_noise(self):
        """Train the noise model with scheduler updates."""
        return 3
"#,
    )];
    let entries = [AlgorithmTreeEntry::file("code/solver.py", Some(156))];
    let index = build_algorithm_index_from_entries(
        &entries,
        &AlgorithmIndexOptions {
            max_files: Some(10),
            code_roots: Some(vec!["code".to_string()]),
        },
        |_| Ok(files[0].1.to_string()),
    );
    let query = "reverse noise scheduler cosine";
    let from_index = suggest_index_candidates(query, &index.modules, 5);
    let from_source = suggest_code_candidates(query, &files, 5);
    assert_eq!(from_index, from_source);
    assert_eq!(
        from_index
            .iter()
            .map(|candidate| candidate.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["noise_scheduler", "Trainer.train_noise"]
    );
}

#[test]
fn native_alignment_candidates_match_legacy_ddpm_baseline() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config: Vec<serde_json::Value> = serde_json::from_str(
        &fs::read_to_string(repository.join("scripts/align-baselines.json"))
            .expect("alignment baseline config is readable"),
    )
    .expect("alignment baseline config is valid JSON");
    let pair = config
        .iter()
        .find(|pair| pair["name"] == "DDPM x ddpm-2d")
        .expect("DDPM alignment pair exists");
    let project = repository.join(pair["project"].as_str().unwrap());
    let sources = pair["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| {
            let relative = value.as_str().unwrap();
            let source = fs::read_to_string(project.join(relative)).unwrap();
            (relative.to_string(), source)
        })
        .collect::<Vec<_>>();
    let files = sources
        .iter()
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect::<Vec<_>>();
    let mut recall1 = 0usize;
    let mut recall3 = 0usize;
    let mut first_candidates = Vec::new();
    let annotations = pair["annotations"].as_array().unwrap();
    for annotation in annotations {
        let quote = annotation[0].as_str().unwrap();
        let expected = annotation[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .unwrap()
                    .split('.')
                    .next()
                    .unwrap()
                    .to_string()
            })
            .collect::<HashSet<_>>();
        let picks = suggest_code_candidates(quote, &files, 3);
        if picks
            .first()
            .is_some_and(|candidate| expected.contains(&candidate.symbol))
        {
            recall1 += 1;
        }
        if picks
            .iter()
            .any(|candidate| expected.contains(&candidate.symbol))
        {
            recall3 += 1;
        }
        if first_candidates.is_empty() {
            first_candidates = picks
                .iter()
                .map(|candidate| candidate.symbol.clone())
                .collect();
        }
    }
    assert_eq!(
        first_candidates,
        vec!["sample_ddpm", "train_ddpm", "eight_gaussians"]
    );
    assert_eq!((recall1, recall3, annotations.len()), (10, 10, 12));
    assert_eq!(
        pair["baseline"]["recall1"].as_u64().unwrap() as usize,
        recall1
    );
    assert_eq!(
        pair["baseline"]["recall3"].as_u64().unwrap() as usize,
        recall3
    );
}

#[test]
fn memory_candidates_normalize_external_locations_before_local_fallbacks() {
    let locations = vec![
        CodeLocation {
            path: "  code/mha.py  ".to_string(),
            start_line: 83,
            end_line: 130,
            symbol: "forward".to_string(),
            kind: "method".to_string(),
            reason: "codebase-memory-mcp · 图检索 · Method".to_string(),
            score: 99.0,
        },
        CodeLocation {
            path: "code/fallback.py".to_string(),
            start_line: 9,
            end_line: 2,
            symbol: "   ".to_string(),
            kind: "function".to_string(),
            reason: " ".to_string(),
            score: 2.6,
        },
        CodeLocation {
            path: "      ".to_string(),
            start_line: 1,
            end_line: 1,
            symbol: "bad".to_string(),
            kind: "function".to_string(),
            reason: String::new(),
            score: 1.0,
        },
    ];
    let remote = memory_candidates(&locations);
    assert_eq!(remote.len(), 2);
    assert_eq!(remote[0].path, "code/mha.py");
    assert_eq!(remote[0].start, 83);
    assert_eq!(remote[0].end, 130);
    assert_eq!(remote[0].symbol, "forward");
    assert_eq!(remote[0].score, 99);
    assert!(remote[0].is_method);
    assert_eq!(remote[1].end, 9);
    assert_eq!(remote[1].symbol, "fallback.py");
    assert_eq!(remote[1].reason, "codebase-memory-mcp");
    assert_eq!(remote[1].score, 3);

    let local = suggest_code_candidates(
        "noise schedule",
        &[(
            "code/diffusion.py",
            "def noise_schedule():\n    \"\"\"Noise schedule helper.\"\"\"\n    return 1\n",
        )],
        5,
    );
    let merged = merge_code_candidates(&remote, &local, 5);
    assert_eq!(merged[0].path, "code/mha.py");
    assert!(merged.len() <= 5);
    assert!(merged[1..].iter().all(|item| item.path != "code/mha.py"));
    assert!(merged.iter().any(|item| item.path == "code/diffusion.py"));
}

#[test]
fn merge_code_candidates_deduplicates_overlaps_and_clamps_limit() {
    let primary = memory_candidates(&[CodeLocation {
        path: "code/diffusion.py".to_string(),
        start_line: 3,
        end_line: 6,
        symbol: "noise_schedule".to_string(),
        kind: "function".to_string(),
        reason: "codebase-memory-mcp".to_string(),
        score: 10.0,
    }]);
    let fallback = suggest_code_candidates(
        "noise schedule",
        &[(
            "code/diffusion.py",
            "def noise_schedule():\n    \"\"\"Noise schedule helper.\"\"\"\n    return 1\n",
        )],
        5,
    );
    let merged = merge_code_candidates(&primary, &fallback, 5);
    assert_eq!(
        merged
            .iter()
            .filter(|candidate| {
                candidate.path == "code/diffusion.py" && candidate.symbol == "noise_schedule"
            })
            .count(),
        1
    );
    assert_eq!(merge_code_candidates(&primary, &fallback, 0).len(), 1);
    assert_eq!(merge_code_candidates(&primary, &fallback, 1).len(), 1);

    let many = (0..12)
        .map(|index| CodeCandidate {
            path: format!("code/module_{index}.py"),
            start: 1,
            end: 2,
            symbol: format!("symbol_{index}"),
            score: 1,
            is_method: false,
            reason: String::new(),
        })
        .collect::<Vec<_>>();
    assert_eq!(merge_code_candidates(&many, &[], 99).len(), 8);
    assert_eq!(merge_code_candidates(&many, &[], 3).len(), 3);
}
