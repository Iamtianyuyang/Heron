use std::path::Path;

use heron_domain::paths::relative_path;
use tree_sitter::{Node, Parser};

use crate::walk::{
    collect_files, limit_label, read_bounded_path, BoundedReadError, Limits, ReadBudget,
};
use crate::{IndexDiagnostic, IndexResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CSymbol {
    pub relative_path: String,
    pub name: String,
    pub start_line: u32,
    pub end_line: u32,
}

pub fn index_c_family(root: &Path) -> Result<IndexResult<CSymbol>, String> {
    index_c_family_with(root, Limits::default())
}

fn index_c_family_with(root: &Path, limits: Limits) -> Result<IndexResult<CSymbol>, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve the plugin root: {error}"))?;
    let mut diagnostics = Vec::new();
    let files = collect_files(
        &root,
        &limits,
        &heron_domain::is_runtime_dir,
        &is_c_family_source,
        &mut diagnostics,
    )?;
    let mut symbols = Vec::new();
    let mut read_budget = ReadBudget::new(&limits);
    for file in files {
        let relative = relative_path(&root, &file);
        let extension = file
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let language = match extension.as_str() {
            "c" | "h" => tree_sitter_c::LANGUAGE,
            "cpp" | "cc" | "cxx" | "hpp" | "cu" | "cuh" => tree_sitter_cpp::LANGUAGE,
            _ => continue,
        };
        let read = read_bounded_path(&file, limits.source_file_bytes);
        let bytes_read = match &read {
            Ok(bytes) => bytes.len() as u64,
            Err(error) => error.bytes_read(),
        };
        read_budget.charge(bytes_read, &relative)?;
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(BoundedReadError::TooLarge { .. }) => {
                diagnostics.push(IndexDiagnostic {
                    path: relative,
                    reason: format!(
                        "exceeds the {} source file limit",
                        limit_label(limits.source_file_bytes)
                    ),
                });
                continue;
            }
            Err(BoundedReadError::NotRegularFile) => {
                diagnostics.push(IndexDiagnostic {
                    path: relative,
                    reason: "not a regular file".to_string(),
                });
                continue;
            }
            Err(BoundedReadError::Io { error, .. }) => {
                diagnostics.push(IndexDiagnostic {
                    path: relative,
                    reason: format!("cannot read: {error}"),
                });
                continue;
            }
        };
        let source = match String::from_utf8(bytes) {
            Ok(source) => source,
            Err(_) => {
                diagnostics.push(IndexDiagnostic {
                    path: relative,
                    reason: "not valid UTF-8".to_string(),
                });
                continue;
            }
        };
        let mut parser = Parser::new();
        parser
            .set_language(&language.into())
            .map_err(|error| format!("cannot prepare a parser for `{relative}`: {error}"))?;
        let Some(tree) = parser.parse(&source, None) else {
            diagnostics.push(IndexDiagnostic {
                path: relative,
                reason: "parse failed: parse returned no tree".to_string(),
            });
            continue;
        };
        collect_functions(
            tree.root_node(),
            source.as_bytes(),
            &relative,
            &limits,
            &mut symbols,
        )?;
    }
    symbols.sort_by(|left, right| {
        left.relative_path
            .cmp(&right.relative_path)
            .then(left.start_line.cmp(&right.start_line))
    });
    Ok(IndexResult {
        symbols,
        diagnostics,
    })
}

fn is_c_family_source(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "cu" | "cuh")
    )
}

fn collect_functions(
    root: Node<'_>,
    source: &[u8],
    path: &str,
    limits: &Limits,
    out: &mut Vec<CSymbol>,
) -> Result<(), String> {
    let mut stack = vec![(root, 0_usize)];
    let mut nodes = 0_usize;
    while let Some((node, depth)) = stack.pop() {
        if depth > limits.max_ast_depth {
            return Err(format!(
                "`{path}` exceeds the {} AST nesting limit",
                limits.max_ast_depth
            ));
        }
        nodes += 1;
        if nodes > limits.max_ast_nodes {
            return Err(format!(
                "`{path}` exceeds the {} AST node limit",
                limits.max_ast_nodes
            ));
        }
        if node.kind() == "function_definition" {
            if let Some(name) = function_name(node, source) {
                out.push(CSymbol {
                    relative_path: path.to_string(),
                    name,
                    start_line: node.start_position().row as u32 + 1,
                    end_line: node.end_position().row as u32 + 1,
                });
            }
        }
        for index in 0..node.child_count() {
            if let Some(child) = node.child(index) {
                stack.push((child, depth + 1));
            }
        }
    }
    Ok(())
}

pub(crate) fn function_name(node: Node<'_>, source: &[u8]) -> Option<String> {
    identifier(node.child_by_field_name("declarator")?, source)
}

fn identifier(root: Node<'_>, source: &[u8]) -> Option<String> {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if matches!(
            node.kind(),
            "identifier" | "field_identifier" | "type_identifier"
        ) {
            return node.utf8_text(source).ok().map(str::to_string);
        }
        for index in (0..node.child_count()).rev() {
            if let Some(child) = node.child(index) {
                stack.push(child);
            }
        }
        if let Some(declarator) = node.child_by_field_name("declarator") {
            stack.push(declarator);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::time::Duration;

    use super::*;

    #[cfg(unix)]
    fn index_with_timeout(root: std::path::PathBuf) -> Result<IndexResult<CSymbol>, String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(index_c_family(&root));
        });
        receiver
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| {
                panic!("indexing did not finish; a special file must never be opened")
            })
    }

    #[test]
    fn indexes_c_family_functions() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(temp.path().join("src")).unwrap();
        std::fs::write(
            temp.path().join("src/kernels.cu"),
            "__global__ void gpu_1d1r(float *out, const float *in) {\n    out[0] = in[0];\n}\n\nstatic float helper(float x) {\n    return x + 1.0f;\n}\n",
        )
        .unwrap();
        let result = index_c_family(temp.path()).unwrap();
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert!(result.symbols.len() >= 2);
        let kernel = result
            .symbols
            .iter()
            .find(|symbol| symbol.name == "gpu_1d1r")
            .expect("gpu_1d1r missing");
        assert_eq!(kernel.relative_path, "src/kernels.cu");
        assert!(kernel.start_line > 0 && kernel.end_line >= kernel.start_line);
        assert!(result
            .symbols
            .iter()
            .any(|symbol| symbol.relative_path.ends_with(".cu")));
    }

    #[test]
    fn errors_when_c_nesting_exceeds_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        let mut source = String::new();
        for _ in 0..40 {
            source.push_str("namespace nested {\n");
        }
        source.push_str("void f() {}\n");
        for _ in 0..40 {
            source.push_str("}\n");
        }
        std::fs::write(temp.path().join("deep.cpp"), source).unwrap();
        let limits = Limits {
            max_ast_depth: 8,
            ..Limits::default()
        };
        let error = index_c_family_with(temp.path(), limits).unwrap_err();
        assert!(
            error.contains("AST nesting limit"),
            "unexpected error: {error}"
        );
        assert!(
            error.contains("deep.cpp"),
            "error must name the path: {error}"
        );
    }

    #[test]
    fn errors_when_total_source_bytes_exceed_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("one.c"), "int one(void) {}\n").unwrap();
        std::fs::write(temp.path().join("two.c"), "int two(void) {}\n").unwrap();
        let limits = Limits {
            max_total_source_bytes: 20,
            ..Limits::default()
        };
        let error = index_c_family_with(temp.path(), limits).unwrap_err();
        assert!(
            error.contains("20 bytes total source limit"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn skips_an_undecodable_source_file() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("bad.c"), [0xFF_u8, 0xFE, 0x00]).unwrap();
        std::fs::write(temp.path().join("good.c"), "int good(void) { return 0; }\n").unwrap();
        let result = index_c_family(temp.path()).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].name, "good");
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].path, "bad.c");
        assert!(
            result.diagnostics[0].reason.contains("not valid UTF-8"),
            "unexpected reason: {}",
            result.diagnostics[0].reason
        );
    }

    #[test]
    fn skips_an_oversized_source_file() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("big.c"), "a".repeat(64)).unwrap();
        std::fs::write(temp.path().join("good.c"), "int good(void) { return 0; }\n").unwrap();
        let limits = Limits {
            source_file_bytes: 32,
            ..Limits::default()
        };
        let result = index_c_family_with(temp.path(), limits).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].name, "good");
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].path, "big.c");
        assert!(
            result.diagnostics[0]
                .reason
                .contains("exceeds the 32 bytes source file limit"),
            "unexpected reason: {}",
            result.diagnostics[0].reason
        );
    }

    #[test]
    fn over_cap_source_probes_count_toward_the_total_budget() {
        let temp = tempfile::tempdir().unwrap();
        let source_file_bytes = 32_u64;
        for index in 0..4 {
            std::fs::write(
                temp.path().join(format!("file{index}.c")),
                "x".repeat((source_file_bytes + 1) as usize),
            )
            .unwrap();
        }
        let aggregate_limit = 3 * (source_file_bytes + 1) - 1;
        let limits = Limits {
            source_file_bytes,
            max_total_source_bytes: aggregate_limit,
            ..Limits::default()
        };

        let error = index_c_family_with(temp.path(), limits).unwrap_err();
        assert!(
            error.contains(&format!("{aggregate_limit} bytes total source limit")),
            "unexpected error: {error}"
        );
        assert!(
            error.contains("file2.c"),
            "the third over-cap probe must fail the index: {error}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn skips_a_fifo_named_like_a_source() {
        use std::os::unix::ffi::OsStrExt;

        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("x.c");
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        let result = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(result, 0, "failed to create the test FIFO");
        std::fs::write(temp.path().join("good.c"), "int good(void) { return 0; }\n").unwrap();
        let result =
            index_with_timeout(temp.path().to_path_buf()).expect("indexing a FIFO must not fail");
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].name, "good");
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].path, "x.c");
        assert!(
            result.diagnostics[0].reason.contains("not a regular file"),
            "unexpected reason: {}",
            result.diagnostics[0].reason
        );
    }

    #[cfg(unix)]
    #[test]
    fn deduplicates_a_file_reached_through_two_names() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("source.c"),
            "int once(void) { return 0; }\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(temp.path().join("source.c"), temp.path().join("alias.c"))
            .expect("failed to create the test file link");
        let result = index_c_family(temp.path()).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].name, "once");
    }
}
