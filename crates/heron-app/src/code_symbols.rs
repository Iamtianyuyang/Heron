//! Lightweight code outlines for the current source file.
//!
//! The local parser reads declarations line by line and never executes project
//! code. Unsupported languages return an empty plain report. Remote outlines
//! from codebase-memory-mcp are mapped into the same shape so the sidebar and
//! current-file symbol search share one renderer.

use std::sync::OnceLock;

use regex::Regex;

use crate::code_memory::Outline;
#[cfg(test)]
use crate::code_memory::OutlineSymbol;

const MAX_SYMBOLS: usize = 3000;
const DETAIL_LIMIT: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeSymbolKind {
    Class,
    Function,
    Method,
    Interface,
    Trait,
    Struct,
    Enum,
    Type,
    Constant,
    Variable,
    Macro,
}

impl CodeSymbolKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Class => "class",
            Self::Function => "function",
            Self::Method => "method",
            Self::Interface => "interface",
            Self::Trait => "trait",
            Self::Struct => "struct",
            Self::Enum => "enum",
            Self::Type => "type",
            Self::Constant => "constant",
            Self::Variable => "variable",
            Self::Macro => "macro",
        }
    }
}

impl std::str::FromStr for CodeSymbolKind {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "class" => Ok(Self::Class),
            "function" => Ok(Self::Function),
            "method" => Ok(Self::Method),
            "interface" => Ok(Self::Interface),
            "trait" => Ok(Self::Trait),
            "struct" => Ok(Self::Struct),
            "enum" => Ok(Self::Enum),
            "type" => Ok(Self::Type),
            "constant" => Ok(Self::Constant),
            "variable" => Ok(Self::Variable),
            "macro" => Ok(Self::Macro),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeSymbolLanguage {
    Python,
    TypeScript,
    Rust,
    Go,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeSymbol {
    pub id: String,
    pub name: String,
    pub kind: CodeSymbolKind,
    pub line: u32,
    pub end_line: u32,
    pub depth: u32,
    pub parent: Option<String>,
    pub detail: String,
}

impl CodeSymbol {
    pub fn qualified_name(&self) -> String {
        match &self.parent {
            Some(parent) if !parent.is_empty() => format!("{parent}.{}", self.name),
            _ => self.name.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeSymbolReport {
    pub symbols: Vec<CodeSymbol>,
    pub language: CodeSymbolLanguage,
    pub truncated: bool,
}

struct PendingSymbol {
    indent: u32,
    index: usize,
}

fn indentation(line: &str) -> u32 {
    let mut width = 0;
    for character in line.chars() {
        match character {
            ' ' => width += 1,
            '\t' => width += 4,
            _ => break,
        }
    }
    width
}

fn extension_of(path: &str) -> String {
    path.to_ascii_lowercase()
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn language_of(path: &str) -> CodeSymbolLanguage {
    let extension = extension_of(path);
    match extension.as_str() {
        "py" | "pyi" => CodeSymbolLanguage::Python,
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => CodeSymbolLanguage::TypeScript,
        "rs" => CodeSymbolLanguage::Rust,
        "go" => CodeSymbolLanguage::Go,
        _ => CodeSymbolLanguage::Plain,
    }
}

fn clean_detail(line: &str) -> String {
    line.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(DETAIL_LIMIT)
        .collect()
}

fn split_lines(content: &str) -> Vec<&str> {
    static LINE_BREAK: OnceLock<Regex> = OnceLock::new();
    let pattern =
        LINE_BREAK.get_or_init(|| Regex::new(r"\r\n?|\n").expect("valid line break regex"));
    pattern.split(content).collect()
}

fn is_comment(trimmed: &str) -> bool {
    trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed
            .strip_prefix('#')
            .is_some_and(|rest| rest.chars().next().is_some_and(char::is_whitespace))
        || trimmed
            .strip_prefix("--")
            .is_some_and(|rest| rest.chars().next().is_some_and(char::is_whitespace))
}

fn compiled<'a>(static_regex: &'a OnceLock<Regex>, pattern: &'static str) -> &'a Regex {
    static_regex.get_or_init(|| Regex::new(pattern).expect("valid code symbol regex"))
}
mod extract;
mod outline;

pub use extract::*;
pub use outline::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_python_classes_methods_and_functions_with_line_spans() {
        let report = extract_code_symbols(
            "vllm/attention/layer.py",
            &[
                "class Attention(nn.Module):",
                "    def __init__(self, heads: int):",
                "        self.heads = heads",
                "",
                "    def forward(self, hidden):",
                "        return hidden",
                "",
                "def build_attention(scale: float):",
                "    return Attention(scale)",
            ]
            .join("\n"),
        );
        assert_eq!(report.language, CodeSymbolLanguage::Python);
        let actual: Vec<_> = report
            .symbols
            .iter()
            .map(|symbol| {
                (
                    symbol.name.as_str(),
                    symbol.kind,
                    symbol.line,
                    symbol.end_line,
                    symbol.depth,
                )
            })
            .collect();
        assert_eq!(
            actual,
            vec![
                ("Attention", CodeSymbolKind::Class, 1, 7, 0),
                ("__init__", CodeSymbolKind::Method, 2, 4, 1),
                ("forward", CodeSymbolKind::Method, 5, 7, 1),
                ("build_attention", CodeSymbolKind::Function, 8, 9, 0),
            ]
        );
    }

    #[test]
    fn understands_typescript_functions_interfaces_and_class_methods() {
        let report = extract_code_symbols(
            "src/server.ts",
            &[
                "export interface CacheOptions {",
                "  limit: number;",
                "}",
                "export async function warmCache(options: CacheOptions) {",
                "  return options.limit;",
                "}",
                "export class Cache {",
                "  constructor(private limit: number) {}",
                "  async get(key: string): Promise<string> {",
                "    return key;",
                "  }",
                "}",
            ]
            .join("\n"),
        );
        let actual: Vec<_> = report
            .symbols
            .iter()
            .map(|symbol| (symbol.name.as_str(), symbol.kind))
            .collect();
        assert_eq!(
            actual,
            vec![
                ("CacheOptions", CodeSymbolKind::Interface),
                ("warmCache", CodeSymbolKind::Function),
                ("Cache", CodeSymbolKind::Class),
                ("constructor", CodeSymbolKind::Method),
                ("get", CodeSymbolKind::Method),
            ]
        );
    }

    #[test]
    fn supports_rust_impl_methods_and_go_receiver_methods() {
        let rust = extract_code_symbols(
            "src/cache.rs",
            "pub struct Cache<T> { value: T }\nimpl<T> Cache<T> {\n    pub async fn get(&self) -> T {\n        self.value\n    }\n}\npub fn open() {}",
        );
        let rust_symbols: Vec<_> = rust
            .symbols
            .iter()
            .map(|symbol| format!("{}:{}", symbol.kind.as_str(), symbol.name))
            .collect();
        assert!(rust_symbols.contains(&"method:get".to_string()));
        assert!(rust_symbols.contains(&"struct:Cache".to_string()));
        assert!(rust_symbols.contains(&"function:open".to_string()));

        let go = extract_code_symbols(
            "cache.go",
            "package cache\ntype Cache struct { n int }\nfunc (c *Cache) Get() int {\n return c.n\n}\nfunc Open() *Cache { return nil }",
        );
        let go_symbols: Vec<_> = go
            .symbols
            .iter()
            .map(|symbol| format!("{}:{}", symbol.kind.as_str(), symbol.name))
            .collect();
        assert_eq!(
            go_symbols,
            vec!["struct:Cache", "method:Get", "function:Open"]
        );
    }

    #[test]
    fn filters_by_declaration_or_parent_while_keeping_enclosing_classes() {
        let symbols = extract_code_symbols(
            "cache.py",
            "class Cache:\n    def get(self):\n        return 1\n    def clear(self):\n        return 2\n\ndef open(): pass\n",
        )
        .symbols;
        let names = |query| {
            filter_code_symbols(&symbols, query)
                .into_iter()
                .map(|symbol| symbol.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names("get"), vec!["Cache", "get"]);
        assert_eq!(names("Cache.get"), vec!["Cache", "get"]);
        assert_eq!(names("").len(), 4);
        assert_eq!(names("方法"), vec!["Cache", "get", "clear"]);
    }

    #[test]
    fn converts_memory_outlines_including_cpp_fields_and_macros() {
        let content = [
            "struct BlockInfo {",
            "  int d;",
            "};",
            "#define CHECK(x) x",
            "void run() {}",
        ]
        .join("\n");
        let outline = Outline {
            truncated: true,
            symbols: vec![
                OutlineSymbol {
                    name: "BlockInfo".to_string(),
                    kind: "struct".to_string(),
                    line: 1,
                    end_line: 3,
                    depth: 0,
                    parent: None,
                },
                OutlineSymbol {
                    name: "d".to_string(),
                    kind: "variable".to_string(),
                    line: 2,
                    end_line: 2,
                    depth: 1,
                    parent: Some("BlockInfo".to_string()),
                },
                OutlineSymbol {
                    name: "CHECK".to_string(),
                    kind: "macro".to_string(),
                    line: 4,
                    end_line: 4,
                    depth: 0,
                    parent: None,
                },
                OutlineSymbol {
                    name: "run".to_string(),
                    kind: "function".to_string(),
                    line: 5,
                    end_line: 5,
                    depth: 0,
                    parent: None,
                },
                OutlineSymbol {
                    name: "Unknown".to_string(),
                    kind: "mystery".to_string(),
                    line: 5,
                    end_line: 5,
                    depth: 0,
                    parent: None,
                },
            ],
        };
        let report = outline_report_from_memory("csrc/block.cu", &content, &outline);
        assert!(report.truncated);
        assert_eq!(report.language, CodeSymbolLanguage::Plain);
        let actual: Vec<_> = report
            .symbols
            .iter()
            .map(|symbol| {
                (
                    symbol.name.as_str(),
                    symbol.kind,
                    symbol.line,
                    symbol.end_line,
                    symbol.depth,
                    symbol.parent.as_deref(),
                    symbol.detail.as_str(),
                )
            })
            .collect();
        assert_eq!(
            actual,
            vec![
                (
                    "BlockInfo",
                    CodeSymbolKind::Struct,
                    1,
                    3,
                    0,
                    None,
                    "struct BlockInfo {"
                ),
                (
                    "d",
                    CodeSymbolKind::Variable,
                    2,
                    2,
                    1,
                    Some("BlockInfo"),
                    "int d;"
                ),
                (
                    "CHECK",
                    CodeSymbolKind::Macro,
                    4,
                    4,
                    0,
                    None,
                    "#define CHECK(x) x"
                ),
                (
                    "run",
                    CodeSymbolKind::Function,
                    5,
                    5,
                    0,
                    None,
                    "void run() {}"
                ),
            ]
        );
        let filtered = filter_code_symbols(&report.symbols, "BlockInfo.d");
        assert_eq!(
            filtered
                .iter()
                .map(|symbol| symbol.name.as_str())
                .collect::<Vec<_>>(),
            vec!["BlockInfo", "d"]
        );
        assert_eq!(
            code_language_label("csrc/block.cu", CodeSymbolLanguage::Plain),
            "CUDA"
        );
        assert_eq!(
            code_language_label("include/block.h", CodeSymbolLanguage::Plain),
            "C / C++"
        );
        assert_eq!(
            code_language_label("src/cache.rs", CodeSymbolLanguage::Rust),
            "Rust"
        );
        assert!(has_cbm_source_extension("code/mha.py"));
        assert!(!has_cbm_source_extension("README.md"));
    }

    #[test]
    fn clamps_memory_outline_lines_and_truncates_local_declarations() {
        let outline = Outline {
            truncated: false,
            symbols: vec![OutlineSymbol {
                name: "outside".to_string(),
                kind: "function".to_string(),
                line: 99,
                end_line: 120,
                depth: 0,
                parent: None,
            }],
        };
        let report = outline_report_from_memory("src/one.py", "def one():\n    pass\n", &outline);
        assert_eq!(report.symbols[0].line, 3);
        assert_eq!(report.symbols[0].end_line, 3);
        assert_eq!(report.symbols[0].detail, "");

        let content = (0..3100)
            .map(|index| format!("def function_{index}():\n    pass\n"))
            .collect::<String>();
        let local = extract_code_symbols("src/many.py", &content);
        assert_eq!(local.symbols.len(), MAX_SYMBOLS);
        assert!(local.truncated);
    }
}
