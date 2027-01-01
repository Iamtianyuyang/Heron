use super::*;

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
