use std::fs;
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CSymbol {
    pub relative_path: String,
    pub name: String,
    pub start_line: u32,
    pub end_line: u32,
}

pub fn index_c_family(root: &Path) -> Result<Vec<CSymbol>, String> {
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let mut files = Vec::new();
    collect_files(&root, &root, &mut files)?;
    files.sort();
    let mut symbols = Vec::new();
    for file in files {
        let extension = file
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut parser = Parser::new();
        let language = match extension.as_str() {
            "c" | "h" => tree_sitter_c::LANGUAGE,
            "cpp" | "cc" | "cxx" | "hpp" | "cu" | "cuh" => tree_sitter_cpp::LANGUAGE,
            _ => continue,
        };
        parser
            .set_language(&language.into())
            .map_err(|error| error.to_string())?;
        let source = fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let tree = parser
            .parse(&source, None)
            .ok_or_else(|| "parse returned no tree".to_string())?;
        let relative = file
            .strip_prefix(&root)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        collect_functions(tree.root_node(), source.as_bytes(), &relative, &mut symbols);
    }
    symbols.sort_by(|left, right| {
        left.relative_path
            .cmp(&right.relative_path)
            .then(left.start_line.cmp(&right.start_line))
    });
    Ok(symbols)
}

fn collect_files(root: &Path, directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if file_type.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !matches!(name.as_str(), ".git" | "__pycache__" | "target") {
                collect_files(root, &path, files)?;
            }
        } else if file_type.is_file() {
            let canonical = path.canonicalize().map_err(|error| error.to_string())?;
            if canonical.starts_with(root) {
                files.push(canonical);
            }
        }
    }
    Ok(())
}

fn collect_functions(node: Node, source: &[u8], path: &str, out: &mut Vec<CSymbol>) {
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
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_functions(child, source, path, out);
    }
}

fn function_name(node: Node, source: &[u8]) -> Option<String> {
    let declarator = node.child_by_field_name("declarator")?;
    identifier(declarator, source)
}

fn identifier(node: Node, source: &[u8]) -> Option<String> {
    if matches!(
        node.kind(),
        "identifier" | "field_identifier" | "type_identifier"
    ) {
        return node.utf8_text(source).ok().map(str::to_string);
    }
    if let Some(name) = node.child_by_field_name("declarator") {
        if let Some(found) = identifier(name, source) {
            return Some(found);
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(found) = identifier(child, source) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_c_family_functions() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(temp.path().join("src")).unwrap();
        std::fs::write(
            temp.path().join("src/kernels.cu"),
            "__global__ void gpu_1d1r(float *out, const float *in) {\n    out[0] = in[0];\n}\n\nstatic float helper(float x) {\n    return x + 1.0f;\n}\n",
        )
        .unwrap();
        let symbols = index_c_family(temp.path()).unwrap();
        assert!(symbols.len() >= 2);
        let kernel = symbols
            .iter()
            .find(|symbol| symbol.name == "gpu_1d1r")
            .expect("gpu_1d1r missing");
        assert_eq!(kernel.relative_path, "src/kernels.cu");
        assert!(kernel.start_line > 0 && kernel.end_line >= kernel.start_line);
        assert!(symbols
            .iter()
            .any(|symbol| symbol.relative_path.ends_with(".cu")));
    }
}
