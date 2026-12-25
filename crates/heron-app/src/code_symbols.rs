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

pub fn extract_code_symbols(path: &str, content: &str) -> CodeSymbolReport {
    let language = language_of(path);
    if language == CodeSymbolLanguage::Plain {
        return CodeSymbolReport {
            symbols: Vec::new(),
            language,
            truncated: false,
        };
    }
    let lines = split_lines(content);
    let line_count = lines.len();
    let mut symbols: Vec<CodeSymbol> = Vec::new();
    let mut stack: Vec<PendingSymbol> = Vec::new();
    let mut truncated = false;

    let pop_to = |stack: &mut Vec<PendingSymbol>,
                  symbols: &mut Vec<CodeSymbol>,
                  indent: i64,
                  line: usize| {
        while stack
            .last()
            .is_some_and(|pending| pending.indent as i64 >= indent)
        {
            let closed = stack.pop().unwrap();
            let end_line = (line.saturating_sub(1)).max(symbols[closed.index].line as usize);
            symbols[closed.index].end_line = end_line.min(u32::MAX as usize) as u32;
        }
    };

    for (index, raw) in lines.iter().enumerate() {
        if symbols.len() >= MAX_SYMBOLS {
            truncated = true;
            break;
        }
        let line_number = index + 1;
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() || is_comment(trimmed) {
            continue;
        }
        let indent = indentation(line);

        let mut push = |name: &str,
                        kind: CodeSymbolKind,
                        parent: Option<String>,
                        depth: u32,
                        symbols: &mut Vec<CodeSymbol>,
                        stack: &mut Vec<PendingSymbol>| {
            if symbols.len() >= MAX_SYMBOLS {
                truncated = true;
                return;
            }
            let symbol = CodeSymbol {
                id: format!("{line_number}:{}:{name}", kind.as_str()),
                name: name.to_string(),
                kind,
                line: line_number as u32,
                end_line: line_number as u32,
                depth,
                parent,
                detail: clean_detail(line),
            };
            let symbol_index = symbols.len();
            symbols.push(symbol);
            stack.push(PendingSymbol {
                indent,
                index: symbol_index,
            });
        };

        match language {
            CodeSymbolLanguage::Python => {
                if indent == 0 && !trimmed.starts_with('@') {
                    pop_to(&mut stack, &mut symbols, 0, line_number);
                }
                static PY_DEF: OnceLock<Regex> = OnceLock::new();
                let decorated = compiled(
                    &PY_DEF,
                    r"^(?:async\s+)?def\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(",
                )
                .captures(trimmed);
                if let Some(decorated) = decorated {
                    pop_to(&mut stack, &mut symbols, indent as i64, line_number);
                    let parent_symbol = stack.last().map(|pending| &symbols[pending.index]);
                    let kind = match parent_symbol.map(|symbol| symbol.kind) {
                        Some(CodeSymbolKind::Class) | Some(CodeSymbolKind::Method) => {
                            CodeSymbolKind::Method
                        }
                        _ => CodeSymbolKind::Function,
                    };
                    let parent = parent_symbol.map(|symbol| symbol.name.clone());
                    let depth = stack.len() as u32;
                    push(&decorated[1], kind, parent, depth, &mut symbols, &mut stack);
                    continue;
                }
                static PY_CLASS: OnceLock<Regex> = OnceLock::new();
                let class_match =
                    compiled(&PY_CLASS, r"^class\s+([A-Za-z_][A-Za-z0-9_]*)\b").captures(trimmed);
                if let Some(class_match) = class_match {
                    pop_to(&mut stack, &mut symbols, indent as i64, line_number);
                    let parent = stack
                        .last()
                        .map(|pending| symbols[pending.index].name.clone());
                    let depth = stack.len() as u32;
                    push(
                        &class_match[1],
                        CodeSymbolKind::Class,
                        parent,
                        depth,
                        &mut symbols,
                        &mut stack,
                    );
                }
                continue;
            }
            CodeSymbolLanguage::Rust => {
                static RUST_IMPL: OnceLock<Regex> = OnceLock::new();
                let impl_match = compiled(
                    &RUST_IMPL,
                    r"^(?:unsafe\s+)?impl(?:<[^>]*>)?\s+(?:[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z0-9_]+)*\s+for\s+)?([A-Za-z_][A-Za-z0-9_]*)",
                )
                .captures(trimmed);
                if let Some(impl_match) = impl_match.filter(|_| indent == 0) {
                    let parent = stack
                        .last()
                        .map(|pending| symbols[pending.index].name.clone());
                    let depth = stack.len() as u32;
                    pop_to(&mut stack, &mut symbols, indent as i64, line_number);
                    let parent = if depth == 0 { None } else { parent };
                    let depth = stack.len() as u32;
                    push(
                        &impl_match[1],
                        CodeSymbolKind::Class,
                        parent,
                        depth,
                        &mut symbols,
                        &mut stack,
                    );
                    continue;
                }
                static RUST_FN: OnceLock<Regex> = OnceLock::new();
                let fn_match = compiled(
                    &RUST_FN,
                    r#"^(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:const\s+)?(?:extern\s+"[^"]+"\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)"#,
                )
                .captures(trimmed);
                if let Some(fn_match) = fn_match {
                    pop_to(&mut stack, &mut symbols, indent as i64, line_number);
                    let parent_symbol = stack.last().map(|pending| &symbols[pending.index]);
                    let kind = match parent_symbol.map(|symbol| symbol.kind) {
                        Some(CodeSymbolKind::Class) => CodeSymbolKind::Method,
                        _ => CodeSymbolKind::Function,
                    };
                    let parent = parent_symbol.map(|symbol| symbol.name.clone());
                    let depth = stack.len() as u32;
                    push(&fn_match[1], kind, parent, depth, &mut symbols, &mut stack);
                    continue;
                }
                static RUST_NAMED: OnceLock<Regex> = OnceLock::new();
                let named = compiled(
                    &RUST_NAMED,
                    r"^(?:pub(?:\([^)]*\))?\s+)?(struct|enum|trait|type|const)\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .captures(trimmed);
                if let Some(named) = named {
                    let kind = match &named[1] {
                        "struct" => CodeSymbolKind::Struct,
                        "enum" => CodeSymbolKind::Enum,
                        "trait" => CodeSymbolKind::Trait,
                        "const" => CodeSymbolKind::Constant,
                        _ => CodeSymbolKind::Type,
                    };
                    pop_to(&mut stack, &mut symbols, indent as i64, line_number);
                    let parent = stack
                        .last()
                        .map(|pending| symbols[pending.index].name.clone());
                    let depth = stack.len() as u32;
                    push(&named[2], kind, parent, depth, &mut symbols, &mut stack);
                }
                continue;
            }
            CodeSymbolLanguage::Go => {
                static GO_FN: OnceLock<Regex> = OnceLock::new();
                let fn_match = compiled(
                    &GO_FN,
                    r"^func\s+(?:\([^)]*\)\s*)?([A-Za-z_][A-Za-z0-9_]*)\s*\(",
                )
                .captures(trimmed);
                if let Some(fn_match) = fn_match.filter(|_| indent == 0) {
                    pop_to(&mut stack, &mut symbols, 0, line_number);
                    let kind = if trimmed.starts_with("func (") {
                        CodeSymbolKind::Method
                    } else {
                        CodeSymbolKind::Function
                    };
                    push(&fn_match[1], kind, None, 0, &mut symbols, &mut stack);
                    continue;
                }
                static GO_TYPE: OnceLock<Regex> = OnceLock::new();
                let named = compiled(
                    &GO_TYPE,
                    r"^type\s+([A-Za-z_][A-Za-z0-9_]*)\s+(struct|interface)\b",
                )
                .captures(trimmed);
                if let Some(named) = named.filter(|_| indent == 0) {
                    let kind = if &named[2] == "struct" {
                        CodeSymbolKind::Struct
                    } else {
                        CodeSymbolKind::Interface
                    };
                    pop_to(&mut stack, &mut symbols, 0, line_number);
                    push(&named[1], kind, None, 0, &mut symbols, &mut stack);
                }
                continue;
            }
            CodeSymbolLanguage::TypeScript => {}
            CodeSymbolLanguage::Plain => unreachable!(),
        }

        static TS_CLASS: OnceLock<Regex> = OnceLock::new();
        if let Some(class_match) = compiled(
            &TS_CLASS,
            r"^(?:export\s+)?(?:default\s+)?(?:abstract\s+)?(?:declare\s+)?class\s+([A-Za-z_$][A-Za-z0-9_$]*)",
        )
        .captures(trimmed)
        {
            pop_to(&mut stack, &mut symbols, indent as i64, line_number);
            let parent = stack.last().map(|pending| symbols[pending.index].name.clone());
            let depth = stack.len() as u32;
            push(
                &class_match[1],
                CodeSymbolKind::Class,
                parent,
                depth,
                &mut symbols,
                &mut stack,
            );
            continue;
        }
        static TS_INTERFACE: OnceLock<Regex> = OnceLock::new();
        if let Some(interface_match) = compiled(
            &TS_INTERFACE,
            r"^(?:export\s+)?(?:declare\s+)?interface\s+([A-Za-z_$][A-Za-z0-9_$]*)",
        )
        .captures(trimmed)
        {
            pop_to(&mut stack, &mut symbols, indent as i64, line_number);
            let parent = stack
                .last()
                .map(|pending| symbols[pending.index].name.clone());
            let depth = stack.len() as u32;
            push(
                &interface_match[1],
                CodeSymbolKind::Interface,
                parent,
                depth,
                &mut symbols,
                &mut stack,
            );
            continue;
        }
        static TS_TYPE: OnceLock<Regex> = OnceLock::new();
        if let Some(type_match) = compiled(
            &TS_TYPE,
            r"^(?:export\s+)?(?:declare\s+)?type\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<|=)",
        )
        .captures(trimmed)
        {
            pop_to(&mut stack, &mut symbols, indent as i64, line_number);
            let parent = stack
                .last()
                .map(|pending| symbols[pending.index].name.clone());
            let depth = stack.len() as u32;
            push(
                &type_match[1],
                CodeSymbolKind::Type,
                parent,
                depth,
                &mut symbols,
                &mut stack,
            );
            continue;
        }
        static TS_FUNCTION: OnceLock<Regex> = OnceLock::new();
        if let Some(function_match) = compiled(
            &TS_FUNCTION,
            r"^(?:export\s+)?(?:default\s+)?(?:declare\s+)?(?:async\s+)?function\s*\*?\s*([A-Za-z_$][A-Za-z0-9_$]*)",
        )
        .captures(trimmed)
        {
            pop_to(&mut stack, &mut symbols, indent as i64, line_number);
            let parent = stack.last().map(|pending| symbols[pending.index].name.clone());
            let depth = stack.len() as u32;
            push(
                &function_match[1],
                CodeSymbolKind::Function,
                parent,
                depth,
                &mut symbols,
                &mut stack,
            );
            continue;
        }
        static TS_ARROW: OnceLock<Regex> = OnceLock::new();
        if let Some(arrow_match) = compiled(
            &TS_ARROW,
            r"^(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*(?::[^=]+)?=\s*(?:async\s*)?(?:function\b|(?:\([^)]*\)|[A-Za-z_$][A-Za-z0-9_$]*)\s*(?::[^=]+)?=>)",
        )
        .captures(trimmed)
        {
            pop_to(&mut stack, &mut symbols, indent as i64, line_number);
            let parent = stack.last().map(|pending| symbols[pending.index].name.clone());
            let depth = stack.len() as u32;
            push(
                &arrow_match[1],
                CodeSymbolKind::Function,
                parent,
                depth,
                &mut symbols,
                &mut stack,
            );
            continue;
        }
        let in_class = stack
            .iter()
            .rev()
            .find(|pending| pending.indent < indent)
            .is_some_and(|pending| symbols[pending.index].kind == CodeSymbolKind::Class);
        if in_class {
            static TS_METHOD: OnceLock<Regex> = OnceLock::new();
            let method_match = compiled(
                &TS_METHOD,
                r"^(?:(?:public|private|protected|static|readonly|abstract|override|async|get|set)\s+)*([A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<[^>]*>)?\s*\([^;]*\)\s*(?::[^{;]+)?\{",
            )
            .captures(trimmed);
            if let Some(method_match) = method_match {
                let excluded = matches!(
                    &method_match[1],
                    "if" | "for" | "while" | "switch" | "catch" | "with" | "return"
                );
                if !excluded {
                    pop_to(&mut stack, &mut symbols, indent as i64, line_number);
                    let parent = stack
                        .last()
                        .map(|pending| symbols[pending.index].name.clone());
                    let depth = stack.len() as u32;
                    push(
                        &method_match[1],
                        CodeSymbolKind::Method,
                        parent,
                        depth,
                        &mut symbols,
                        &mut stack,
                    );
                }
            }
        }
    }

    if symbols.len() >= MAX_SYMBOLS {
        truncated = true;
    }
    pop_to(&mut stack, &mut symbols, -1, line_count + 1);
    CodeSymbolReport {
        symbols,
        language,
        truncated,
    }
}

pub fn filter_code_symbols(symbols: &[CodeSymbol], query: &str) -> Vec<CodeSymbol> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return symbols.to_vec();
    }
    let mut visible = vec![false; symbols.len()];
    for (index, symbol) in symbols.iter().enumerate() {
        let parent_match = symbol.parent.as_ref().is_some_and(|parent| {
            format!("{parent}.{}", symbol.name)
                .to_lowercase()
                .contains(&needle)
        });
        if symbol.name.to_lowercase().contains(&needle)
            || parent_match
            || symbol.kind.as_str().contains(&needle)
            || code_symbol_kind_label(symbol.kind)
                .to_lowercase()
                .contains(&needle)
        {
            visible[index] = true;
        }
    }
    for index in 0..symbols.len() {
        if !visible[index] {
            continue;
        }
        let mut depth = symbols[index].depth;
        for parent_index in (0..index).rev() {
            if depth == 0 {
                break;
            }
            if symbols[parent_index].depth < depth {
                visible[parent_index] = true;
                depth = symbols[parent_index].depth;
            }
        }
    }
    symbols
        .iter()
        .zip(visible)
        .filter(|(_, visible)| *visible)
        .map(|(symbol, _)| symbol.clone())
        .collect()
}

pub fn code_symbol_kind_label(kind: CodeSymbolKind) -> &'static str {
    match kind {
        CodeSymbolKind::Class => "类",
        CodeSymbolKind::Function => "函数",
        CodeSymbolKind::Method => "方法",
        CodeSymbolKind::Interface => "接口",
        CodeSymbolKind::Trait => "Trait",
        CodeSymbolKind::Struct => "结构体",
        CodeSymbolKind::Enum => "枚举",
        CodeSymbolKind::Type => "类型",
        CodeSymbolKind::Constant => "常量",
        CodeSymbolKind::Variable => "变量",
        CodeSymbolKind::Macro => "宏",
    }
}

pub fn code_language_label(path: &str, language: CodeSymbolLanguage) -> String {
    let extension = extension_of(path);
    let label = match extension.as_str() {
        "py" | "pyi" => Some("Python"),
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => Some("JS / TS"),
        "rs" => Some("Rust"),
        "go" => Some("Go"),
        "c" => Some("C"),
        "h" => Some("C / C++"),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => Some("C++"),
        "cu" | "cuh" => Some("CUDA"),
        "java" => Some("Java"),
        "kt" | "kts" => Some("Kotlin"),
        "cs" => Some("C#"),
        "swift" => Some("Swift"),
        "rb" => Some("Ruby"),
        "php" => Some("PHP"),
        "scala" => Some("Scala"),
        "lua" => Some("Lua"),
        "r" => Some("R"),
        "jl" => Some("Julia"),
        "hs" => Some("Haskell"),
        "ex" | "exs" => Some("Elixir"),
        "dart" => Some("Dart"),
        "zig" => Some("Zig"),
        "ml" | "mli" => Some("OCaml"),
        "clj" => Some("Clojure"),
        "sh" | "bash" | "zsh" => Some("Shell"),
        "ps1" => Some("PowerShell"),
        "vue" => Some("Vue"),
        "svelte" => Some("Svelte"),
        "html" => Some("HTML"),
        "css" => Some("CSS"),
        "scss" => Some("SCSS"),
        "sql" => Some("SQL"),
        "json" => Some("JSON"),
        "yaml" | "yml" => Some("YAML"),
        "toml" => Some("TOML"),
        "md" => Some("Markdown"),
        _ => None,
    };
    label.map(str::to_string).unwrap_or_else(|| match language {
        CodeSymbolLanguage::Python => "Python".to_string(),
        CodeSymbolLanguage::TypeScript => "JS / TS".to_string(),
        CodeSymbolLanguage::Rust => "Rust".to_string(),
        CodeSymbolLanguage::Go => "Go".to_string(),
        CodeSymbolLanguage::Plain => "通用".to_string(),
    })
}

pub fn has_cbm_source_extension(path: &str) -> bool {
    matches!(
        extension_of(path).as_str(),
        "py" | "pyi"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "rs"
            | "go"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "cxx"
            | "hpp"
            | "hh"
            | "hxx"
            | "cu"
            | "cuh"
            | "java"
            | "kt"
            | "kts"
            | "cs"
            | "swift"
            | "rb"
            | "php"
            | "scala"
            | "lua"
            | "r"
            | "jl"
            | "hs"
            | "ex"
            | "exs"
            | "dart"
            | "zig"
            | "ml"
            | "mli"
            | "clj"
            | "sh"
            | "bash"
            | "zsh"
            | "ps1"
            | "vue"
            | "svelte"
            | "html"
            | "css"
            | "scss"
            | "sql"
    )
}

pub fn outline_report_from_memory(
    path: &str,
    content: &str,
    outline: &Outline,
) -> CodeSymbolReport {
    let lines = split_lines(content);
    let line_count = lines.len().max(1);
    let mut symbols = Vec::new();
    for item in &outline.symbols {
        let Ok(kind) = item.kind.parse::<CodeSymbolKind>() else {
            continue;
        };
        let name = item.name.trim();
        if name.is_empty() || item.line < 1 {
            continue;
        }
        let line = (item.line as usize).clamp(1, line_count);
        let end_line = (item.end_line as usize).min(line_count).max(line);
        let depth = item.depth;
        symbols.push(CodeSymbol {
            id: format!("{line}:{}:{name}", kind.as_str()),
            name: name.to_string(),
            kind,
            line: line as u32,
            end_line: end_line as u32,
            depth,
            parent: item.parent.clone(),
            detail: clean_detail(lines[line - 1]),
        });
    }
    CodeSymbolReport {
        symbols,
        language: language_of(path),
        truncated: outline.truncated,
    }
}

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
