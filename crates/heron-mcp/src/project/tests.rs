use super::candidate::*;
use super::files::*;
use super::range::*;
use super::*;

fn anchor(path: &str, start: u32, end: u32, snippet: &str) -> CodeAnchor {
    CodeAnchor {
        path: path.to_string(),
        symbol: None,
        language: None,
        start,
        end,
        start_column: None,
        end_column: None,
        snippet: snippet.to_string(),
        hash: String::new(),
    }
}

#[test]
fn python_layout_finds_unique_reformatted_block() {
    let resolution = resolve_code_range(
        "import torch\n\ntotal=call(alpha,beta)  # edited comment\n",
        &anchor("code/train.py", 2, 2, "total = call(alpha, beta)"),
    );
    assert_eq!(resolution.status, ResolveStatus::Moved);
    assert_eq!((resolution.start, resolution.end), (3, 3));
}

#[test]
fn python_layout_never_guesses_ambiguous_protected_or_reindented_text() {
    let duplicate = "total=call(alpha,beta)\ntotal=call(alpha,beta)\n";
    assert_eq!(
        resolve_code_range(
            duplicate,
            &anchor("code/train.py", 1, 1, "total = call(alpha, beta)")
        )
        .status,
        ResolveStatus::Stale
    );
    let quoted = resolve_code_range(
        "label=\"a  b\"\n",
        &anchor("code/train.py", 1, 1, "label = \"a b\""),
    );
    assert_eq!(quoted.status, ResolveStatus::Stale);
    let multiline = resolve_code_range(
        "message = \"\"\"a  b\"\"\"\n",
        &anchor("code/train.py", 1, 1, "message = \"\"\"a b\"\"\""),
    );
    assert_eq!(multiline.status, ResolveStatus::Stale);
    let operators = resolve_code_range(
        "value=left / / right\n",
        &anchor("code/train.py", 1, 1, "value = left // right"),
    );
    assert_eq!(operators.status, ResolveStatus::Stale);
    let indentation = resolve_code_range(
        "  value=1\n",
        &anchor("code/train.py", 1, 1, "    value = 1"),
    );
    assert_eq!(indentation.status, ResolveStatus::Stale);
}

#[test]
fn python_layout_supports_stubs_and_stays_python_only() {
    let stub = resolve_code_range(
        "def run(alpha:int)->None:...\n",
        &anchor("code/api.pyi", 1, 1, "def run(alpha: int) -> None: ..."),
    );
    assert_eq!(stub.status, ResolveStatus::Moved);
    assert_eq!((stub.start, stub.end), (1, 1));
    let script = resolve_code_range(
        "total=call(alpha,beta)\n",
        &anchor("code/train.js", 1, 1, "total = call(alpha, beta)"),
    );
    assert_eq!(script.status, ResolveStatus::Stale);
}

#[test]
fn project_reads_reject_hard_links() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir_all(root.join("code")).unwrap();
    let source = root.join("code/train.py");
    fs::write(&source, "steps = 1\n").unwrap();
    fs::hard_link(&source, root.join("code/alias.py")).unwrap();
    let view = ProjectView::new(fs::canonicalize(&root).unwrap());
    let error = view.read_code_source("code/train.py").unwrap_err();
    assert!(
        error.to_string().contains("Hard-linked"),
        "unexpected error: {error}"
    );
}

#[test]
fn opened_file_checks_detect_path_replacement_link_addition_and_truncation() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("train.py");
    fs::write(&source, "steps = 1\n").unwrap();
    let canonical = fs::canonicalize(&source).unwrap();

    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&canonical)
        .unwrap();
    let expected = file_state(&file).unwrap();
    let moved = temp.path().join("moved.py");
    fs::rename(&canonical, &moved).unwrap();
    fs::write(&canonical, "other = 2\n").unwrap();
    let error = read_checked_file(&canonical, &canonical, file, &expected, 1024).unwrap_err();
    assert!(error.to_string().contains("changed"), "{error}");

    let source = moved;
    fs::write(&source, "steps = 1\n").unwrap();
    let canonical = fs::canonicalize(&source).unwrap();
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&canonical)
        .unwrap();
    let expected = file_state(&file).unwrap();
    fs::hard_link(&canonical, temp.path().join("alias.py")).unwrap();
    let error = read_checked_file(&canonical, &canonical, file, &expected, 1024).unwrap_err();
    assert!(
        error.to_string().contains("Hard-linked") || error.to_string().contains("changed"),
        "{error}"
    );

    fs::remove_file(temp.path().join("alias.py")).unwrap();
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&canonical)
        .unwrap();
    let expected = file_state(&file).unwrap();
    file.set_len(1).unwrap();
    let error = read_checked_file(&canonical, &canonical, file, &expected, 1024).unwrap_err();
    assert!(error.to_string().contains("changed"), "{error}");
}
