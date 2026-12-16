export type CodeSymbolKind =
  | "class"
  | "function"
  | "method"
  | "interface"
  | "trait"
  | "struct"
  | "enum"
  | "type"
  | "constant"
  | "variable"
  | "macro";

const CODE_SYMBOL_KINDS: readonly CodeSymbolKind[] = [
  "class",
  "function",
  "method",
  "interface",
  "trait",
  "struct",
  "enum",
  "type",
  "constant",
  "variable",
  "macro",
];

export function isCodeSymbolKind(value: string): value is CodeSymbolKind {
  return (CODE_SYMBOL_KINDS as readonly string[]).includes(value);
}

export interface CodeSymbol {
  id: string;
  name: string;
  kind: CodeSymbolKind;
  line: number;
  endLine: number;
  depth: number;
  parent?: string;
  detail: string;
}

export interface CodeSymbolReport {
  symbols: CodeSymbol[];
  language: "python" | "typescript" | "rust" | "go" | "plain";
  truncated: boolean;
}

interface Pending {
  indent: number;
  symbol: CodeSymbol;
}

const MAX_SYMBOLS = 3000;

function indentation(line: string): number {
  let width = 0;
  for (const char of line) {
    if (char === " ") width += 1;
    else if (char === "\t") width += 4;
    else break;
  }
  return width;
}

function languageOf(path: string): CodeSymbolReport["language"] {
  const extension = path.toLowerCase().split(".").pop() ?? "";
  if (extension === "py" || extension === "pyi") return "python";
  if (["ts", "tsx", "js", "jsx", "mjs", "cjs"].includes(extension)) return "typescript";
  if (extension === "rs") return "rust";
  if (extension === "go") return "go";
  return "plain";
}

function cleanDetail(line: string): string {
  return line.trim().replace(/\s+/g, " ").slice(0, 240);
}

function kindLabel(kind: CodeSymbolKind): string {
  switch (kind) {
    case "class": return "类";
    case "function": return "函数";
    case "method": return "方法";
    case "interface": return "接口";
    case "trait": return "Trait";
    case "struct": return "结构体";
    case "enum": return "枚举";
    case "type": return "类型";
    case "constant": return "常量";
    case "variable": return "变量";
    case "macro": return "宏";
  }
}

/**
 * Lightweight, local code outline. It reads declarations line by line and
 * never executes project code. Unsupported languages simply produce no
 * symbols instead of guessing structure.
 */
export function extractCodeSymbols(path: string, content: string): CodeSymbolReport {
  const language = languageOf(path);
  if (language === "plain") return { symbols: [], language, truncated: false };
  const lines = content.split(/\r\n?|\n/);
  const symbols: CodeSymbol[] = [];
  const stack: Pending[] = [];
  let truncated = false;

  function popTo(indent: number, line: number): void {
    while (stack.length && stack[stack.length - 1].indent >= indent) {
      const closed = stack.pop()!;
      closed.symbol.endLine = Math.max(closed.symbol.line, line - 1);
    }
  }

  function push(
    indent: number,
    name: string,
    kind: CodeSymbolKind,
    lineNumber: number,
    line: string,
  ): void {
    if (symbols.length >= MAX_SYMBOLS) {
      truncated = true;
      return;
    }
    popTo(indent, lineNumber);
    const parent = stack.length ? stack[stack.length - 1].symbol : undefined;
    const symbol: CodeSymbol = {
      id: `${lineNumber}:${kind}:${name}`,
      name,
      kind,
      line: lineNumber,
      endLine: lineNumber,
      depth: stack.length,
      parent: parent?.name,
      detail: cleanDetail(line),
    };
    symbols.push(symbol);
    stack.push({ indent, symbol });
  }

  for (let index = 0; index < lines.length; index += 1) {
    if (symbols.length >= MAX_SYMBOLS) {
      truncated = true;
      break;
    }
    const raw = lines[index];
    const lineNumber = index + 1;
    const line = raw.replace(/\s+$/, "");
    const trimmed = line.trimStart();
    if (!trimmed || /^(#\s|\/\/|\/\*|\*|--\s)/.test(trimmed)) continue;
    const indent = indentation(line);

    if (language === "python") {
      if (indent === 0 && !trimmed.startsWith("@")) {
        popTo(0, lineNumber);
      }
      const decorated = /^(?:async\s+)?def\s+([A-Za-z_]\w*)\s*\(/.exec(trimmed);
      if (decorated) {
        popTo(indent, lineNumber);
        const parent = stack.length ? stack[stack.length - 1].symbol : undefined;
        const kind: CodeSymbolKind =
          parent?.kind === "class" || parent?.kind === "method" ? "method" : "function";
        push(indent, decorated[1], kind, lineNumber, line);
        continue;
      }
      const cls = /^class\s+([A-Za-z_]\w*)\b/.exec(trimmed);
      if (cls) push(indent, cls[1], "class", lineNumber, line);
      continue;
    }

    if (language === "rust") {
      const implMatch = /^(?:unsafe\s+)?impl(?:<[^>]*>)?\s+(?:[A-Za-z_]\w*(?:::\w+)*\s+for\s+)?([A-Za-z_]\w*)/.exec(trimmed);
      if (implMatch && indent === 0) {
        push(indent, implMatch[1], "class", lineNumber, line);
        continue;
      }
      const fn = /^(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:const\s+)?(?:extern\s+"[^"]+"\s+)?fn\s+([A-Za-z_]\w*)/.exec(trimmed);
      if (fn) {
        popTo(indent, lineNumber);
        const parent = stack.length ? stack[stack.length - 1].symbol : undefined;
        push(indent, fn[1], parent?.kind === "class" ? "method" : "function", lineNumber, line);
        continue;
      }
      const named = /^(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum|trait|type|const)\s+([A-Za-z_]\w*)/.exec(trimmed);
      if (named) {
        const keyword = named[0].trim().split(/\s+/).pop()!;
        const kind: CodeSymbolKind =
          keyword === "struct" ? "struct" :
          keyword === "enum" ? "enum" :
          keyword === "trait" ? "trait" :
          keyword === "const" ? "constant" : "type";
        push(indent, named[1], kind, lineNumber, line);
      }
      continue;
    }

    if (language === "go") {
      const fn = /^func\s+(?:\([^)]*\)\s*)?([A-Za-z_]\w*)\s*\(/.exec(trimmed);
      if (fn && indent === 0) {
        push(0, fn[1], trimmed.startsWith("func (") ? "method" : "function", lineNumber, line);
        continue;
      }
      const named = /^type\s+([A-Za-z_]\w*)\s+(struct|interface)\b/.exec(trimmed);
      if (named && indent === 0) {
        push(0, named[1], named[2] === "struct" ? "struct" : "interface", lineNumber, line);
      }
      continue;
    }

    // TypeScript / JavaScript. Top-level declarations may be exported or
    // declared; methods are class-indented declarations ending in a body.
    const classMatch = /^(?:export\s+)?(?:default\s+)?(?:abstract\s+)?(?:declare\s+)?class\s+([A-Za-z_$][\w$]*)/.exec(trimmed);
    if (classMatch) {
      push(indent, classMatch[1], "class", lineNumber, line);
      continue;
    }
    const interfaceMatch = /^(?:export\s+)?(?:declare\s+)?interface\s+([A-Za-z_$][\w$]*)/.exec(trimmed);
    if (interfaceMatch) {
      push(indent, interfaceMatch[1], "interface", lineNumber, line);
      continue;
    }
    const typeMatch = /^(?:export\s+)?(?:declare\s+)?type\s+([A-Za-z_$][\w$]*)\s*(?:<|=)/.exec(trimmed);
    if (typeMatch) {
      push(indent, typeMatch[1], "type", lineNumber, line);
      continue;
    }
    const functionMatch = /^(?:export\s+)?(?:default\s+)?(?:declare\s+)?(?:async\s+)?function\s*\*?\s*([A-Za-z_$][\w$]*)/.exec(trimmed);
    if (functionMatch) {
      push(indent, functionMatch[1], "function", lineNumber, line);
      continue;
    }
    const arrowMatch = /^(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*(?:async\s*)?(?:function\b|(?:\([^)]*\)|[A-Za-z_$][\w$]*)\s*(?::[^=]+)?=>)/.exec(trimmed);
    if (arrowMatch) {
      push(indent, arrowMatch[1], "function", lineNumber, line);
      continue;
    }
    const enclosing = [...stack].reverse().find((item) => item.indent < indent);
    const inClass = enclosing?.symbol.kind === "class";
    if (inClass) {
      const method = /^(?:(?:public|private|protected|static|readonly|abstract|override|async|get|set)\s+)*([A-Za-z_$][\w$]*)\s*(?:<[^>]*>)?\s*\([^;]*\)\s*(?::[^{;]+)?\{/.exec(trimmed);
      if (method && !["if", "for", "while", "switch", "catch", "with", "return"].includes(method[1])) {
        push(indent, method[1], "method", lineNumber, line);
      }
    }
  }

  if (symbols.length >= MAX_SYMBOLS) truncated = true;
  popTo(-1, lines.length + 1);
  return { symbols, language, truncated };
}

export function filterSymbols(
  symbols: readonly CodeSymbol[],
  query: string,
): CodeSymbol[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...symbols];
  const direct = symbols.filter((symbol) =>
    symbol.name.toLowerCase().includes(needle) ||
    (symbol.parent && `${symbol.parent}.${symbol.name}`.toLowerCase().includes(needle)) ||
    symbol.kind.toLowerCase().includes(needle),
  );
  const visible = new Set(direct.map((symbol) => symbol.id));
  // Keep enclosing declarations so indentation remains understandable.
  for (const symbol of symbols) {
    if (!visible.has(symbol.id)) continue;
    let depth = symbol.depth;
    for (let index = symbols.indexOf(symbol) - 1; index >= 0 && depth > 0; index -= 1) {
      if (symbols[index].depth < depth) {
        visible.add(symbols[index].id);
        depth = symbols[index].depth;
      }
    }
  }
  return symbols.filter((symbol) => visible.has(symbol.id));
}

export { kindLabel as codeSymbolKindLabel };

const LANGUAGE_LABELS: Record<string, string> = {
  py: "Python", pyi: "Python",
  ts: "JS / TS", tsx: "JS / TS", js: "JS / TS", jsx: "JS / TS", mjs: "JS / TS", cjs: "JS / TS",
  rs: "Rust", go: "Go",
  c: "C", h: "C / C++",
  cc: "C++", cpp: "C++", cxx: "C++", hpp: "C++", hh: "C++", hxx: "C++",
  cu: "CUDA", cuh: "CUDA",
  java: "Java", kt: "Kotlin", kts: "Kotlin", cs: "C#", swift: "Swift",
  rb: "Ruby", php: "PHP", scala: "Scala", lua: "Lua", r: "R", jl: "Julia",
  hs: "Haskell", ex: "Elixir", exs: "Elixir", dart: "Dart", zig: "Zig",
  ml: "OCaml", mli: "OCaml", clj: "Clojure",
  sh: "Shell", bash: "Shell", zsh: "Shell", ps1: "PowerShell",
  vue: "Vue", svelte: "Svelte", html: "HTML", css: "CSS", scss: "SCSS",
  sql: "SQL", json: "JSON", yaml: "YAML", yml: "YAML", toml: "TOML", md: "Markdown",
};

const CBM_SOURCE_EXTENSIONS = new Set([
  "py", "pyi", "ts", "tsx", "js", "jsx", "mjs", "cjs", "rs", "go",
  "c", "h", "cc", "cpp", "cxx", "hpp", "hh", "hxx", "cu", "cuh",
  "java", "kt", "kts", "cs", "swift", "rb", "php", "scala", "lua",
  "r", "jl", "hs", "ex", "exs", "dart", "zig", "ml", "mli", "clj",
  "sh", "bash", "zsh", "ps1", "vue", "svelte", "html", "css", "scss", "sql",
]);

/** Display label for a source language. Falls back to the local parser label. */
export function codeLanguageLabel(path: string, language: CodeSymbolReport["language"]): string {
  const extension = path.toLowerCase().split(".").pop() ?? "";
  if (LANGUAGE_LABELS[extension]) return LANGUAGE_LABELS[extension];
  switch (language) {
    case "python": return "Python";
    case "typescript": return "JS / TS";
    case "rust": return "Rust";
    case "go": return "Go";
    default: return "通用";
  }
}

/** Whether the extension is a code language codebase-memory-mcp can outline. */
export function hasCbmSourceExtension(path: string): boolean {
  const extension = path.toLowerCase().split(".").pop() ?? "";
  return CBM_SOURCE_EXTENSIONS.has(extension);
}

export interface MemoryOutlineSymbol {
  name: string;
  kind: string;
  line: number;
  endLine: number;
  depth: number;
  parent: string | null;
}

/**
 * Convert a codebase-memory-mcp outline into the local outline shape so the
 * sidebar and symbol search share one renderer. Line numbers stay on-disk
 * declarations; detail comes from the current source line.
 */
export function outlineReportFromMemory(
  path: string,
  content: string,
  outline: { symbols: MemoryOutlineSymbol[]; truncated: boolean },
): CodeSymbolReport {
  const lines = content.split(/\r\n?|\n/);
  const lineCount = Math.max(1, lines.length);
  const symbols: CodeSymbol[] = [];
  for (const item of outline.symbols) {
    if (!isCodeSymbolKind(item.kind)) continue;
    const name = typeof item.name === "string" ? item.name.trim() : "";
    if (!name || !Number.isFinite(item.line) || item.line < 1) continue;
    const line = Math.min(lineCount, Math.max(1, Math.trunc(item.line)));
    const endLine = Math.max(
      line,
      Math.min(
        lineCount,
        Number.isFinite(item.endLine) ? Math.trunc(item.endLine) : line,
      ),
    );
    const depth = Number.isFinite(item.depth) ? Math.max(0, Math.trunc(item.depth)) : 0;
    symbols.push({
      id: `${line}:${item.kind}:${name}`,
      name,
      kind: item.kind,
      line,
      endLine,
      depth,
      parent: item.parent ?? undefined,
      detail: cleanDetail(lines[line - 1] ?? ""),
    });
  }
  return {
    symbols,
    language: languageOf(path),
    truncated: outline.truncated,
  };
}
