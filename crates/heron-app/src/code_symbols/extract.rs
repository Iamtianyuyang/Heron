use super::*;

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
