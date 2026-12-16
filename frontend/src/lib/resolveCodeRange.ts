import type { CodeAnchor } from "./types";

export interface ResolvedCodeRange {
  start: number;
  end: number;
  /** Monaco columns when a one-line selection moved horizontally. */
  startColumn?: number;
  endColumn?: number;
  /** exact: stored range still matches; moved: snippet found elsewhere; stale: cannot locate. */
  status: "exact" | "moved" | "stale";
}

/** A selection inside a name is still legal, but it does not name the entire symbol. */
export function wholeIdentifierAt(text: string, offset: number, name: string) {
  if (!/^[$_\p{ID_Start}][$_\p{ID_Continue}\u200c\u200d]*$/u.test(name)) return false;
  const end = offset + name.length;
  return !/[$\p{ID_Continue}\u200c\u200d]$/u.test(text.slice(Math.max(0,offset-2),offset)) &&
    !/^[$\p{ID_Continue}\u200c\u200d]/u.test(text.slice(end,end+2));
}

function uniqueOffset(text: string, snippet: string, symbol: boolean) {
  let first = -1;
  for (let at = text.indexOf(snippet); at !== -1; at = text.indexOf(snippet, at + 1)) {
    if (symbol && !wholeIdentifierAt(text, at, snippet)) continue;
    if (first !== -1) return -1;
    first = at;
  }
  return first;
}

// Only horizontal layout may differ. Keep indentation, comments, quoted text,
// compound operators and token boundaries. Never collapse multiline strings.
export function pythonLayout(source: string) {
  let multiline = "";
  return source.split(/\r?\n/).map(line => {
    if (multiline) {
      if (line.includes(multiline)) multiline = "";
      return JSON.stringify([line]);
    }
    const indent = /^[ \t]*/.exec(line)![0];
    const tokens = [indent];
    const token = /[ \t]+|#.*|"""|'''|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|[$_\p{ID_Start}][$\p{ID_Continue}]*|\d+(?:\.\d+)?|\*\*=|\/\/=|<<=|>>=|==|!=|<=|>=|:=|->|\*\*|\/\/|<<|>>|[-+*\/%&^|@]=|./gu;
    token.lastIndex = indent.length;
    let item: RegExpExecArray | null;
    while ((item = token.exec(line))) {
      const text = item[0];
      if (text === '"""' || text === "'''") {
        if (!line.includes(text, token.lastIndex)) multiline = text;
        return JSON.stringify([line]);
      }
      if (text === "'" || text === '"' || text === "\\") return JSON.stringify([line]);
      if (text !== " " && text.trim()) tokens.push(text);
    }
    return JSON.stringify(tokens);
  }).join("\n");
}

function pythonLayoutRange(text: string, snippet: string, count: number): ResolvedCodeRange | undefined {
  if (text.length > 1_048_576 || snippet.length > 4000) return;
  const contents = "\n" + pythonLayout(text) + "\n";
  const key = "\n" + pythonLayout(snippet) + "\n";
  const pos = contents.indexOf(key);
  if (pos === -1 || contents.indexOf(key, pos + 1) !== -1) return;
  const start = contents.slice(0,pos).split("\n").length;
  return { status:"moved", start, end:start+count-1 };
}

/** Compares full lines except the last, which only has to match its stored prefix. */
function matchesSelectionColumns(
  lines: string[],
  start: number,
  end: number,
  startColumn: number,
  endColumn: number,
  snippetLines: string[],
): boolean {
  const first = lines[start - 1].slice(startColumn - 1);
  if (snippetLines.length === 1) {
    const selected = endColumn === 1 ? first : first.slice(0, endColumn - startColumn);
    return selected === snippetLines[0];
  }
  if (first !== snippetLines[0]) return false;
  for (let index = 1; index < snippetLines.length - 1; index += 1) {
    if (lines[start - 1 + index] !== snippetLines[index]) return false;
  }
  const storedLast = snippetLines[snippetLines.length - 1];
  const last = lines[end - 1];
  return endColumn > 1 ? last.slice(0, endColumn - 1) === storedLast : last.trim() === storedLast.trim();
}

/**
 * Locate a stored code anchor in the current file text. The stored range is
 * tried first; when lines shifted, a unique snippet match gives the new range.
 * Ambiguous snippets are stale instead of guessing.
 *
 * Anchors written without columns keep the whole-line comparison. Their unique
 * snippet match is `exact` when it lands on the stored lines (or, for anchors
 * written before #17, on the line above the stored end that the buggy range
 * counted); the file is not rewritten.
 */
export function resolveCodeRange(
  content: string,
  code: Pick<CodeAnchor, "start" | "end" | "snippet"> &
    Partial<Pick<CodeAnchor, "startColumn" | "endColumn" | "symbol" | "path">>,
): ResolvedCodeRange {
  const text = content.replace(/\r\n?/g, "\n");
  const lines = text.split("\n");
  const start = Math.max(1, Math.min(code.start, lines.length));
  const end = Math.max(start, Math.min(code.end, lines.length));
  const snippet = (code.snippet ?? "").replace(/\r\n?/g, "\n");
  const snippetLines = snippet.split("\n");
  const columns = code.startColumn != null && code.endColumn != null;
  const precise = columns && code.start === code.end && snippetLines.length === 1 &&
    code.endColumn! - code.startColumn! === snippet.length;
  const symbol = precise && !!code.symbol && code.symbol === snippet;
  if (snippet.trim() && code.start === start && code.end === end) {
    const exact = columns
      ? matchesSelectionColumns(lines, start, end, code.startColumn!, code.endColumn!, snippetLines)
      : lines.slice(start - 1, end).join("\n").trim() === snippet.trim();
    if (exact && (!symbol || wholeIdentifierAt(lines[start - 1], code.startColumn! - 1, snippet))) {
      return { start, end, status: "exact" };
    }
  }
  if (snippet.trim()) {
    const first = uniqueOffset(text, snippet, symbol);
    if (first !== -1) {
      const line = text.slice(0, first).split("\n").length;
      const movedEnd = line + snippetLines.length - 1;
      if (!columns && line === code.start && (movedEnd === code.end || movedEnd === code.end - 1)) {
        return { start: line, end: movedEnd, status: "exact" };
      }
      if (precise) {
        const startColumn = first - text.lastIndexOf("\n", first - 1);
        if (startColumn !== code.startColumn) return {
          start: line, end: movedEnd, status: "moved", startColumn, endColumn: startColumn + snippet.length,
        };
      }
      return { start: line, end: movedEnd, status: "moved" };
    }
  }
  // A duplicate literal match must never be resolved by the layout fallback.
  if (/\.pyi?$/i.test(code.path ?? "") && snippet.trim() && !text.includes(snippet) &&
      (!columns || code.startColumn === 1)) {
    const match = pythonLayoutRange(text, snippet, snippetLines.length);
    if (match) return match;
  }
  return { start, end, status: "stale" };
}
