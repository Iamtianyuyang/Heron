import type { CodeAnchor, CodeSelection } from "./types";
import { quoteHash } from "./theoryAnchors";

function utf8Slice(text: string, maxBytes: number): string {
  const bytes = new TextEncoder().encode(text);
  if (bytes.length <= maxBytes) return text;
  let end = maxBytes;
  while (end > 0 && (bytes[end] & 0xc0) === 0x80) end--;
  return new TextDecoder().decode(bytes.slice(0, end));
}

/**
 * Normalize a Monaco selection before it becomes an anchor. A selection that
 * ends at column 1 of the line after its last line is stored as that last line,
 * so `endLine = startLine + lineCount - 1`. The end line comes from the
 * selection coordinates, not from a trailing-newline test, so a deliberately
 * selected blank last line survives whether or not Monaco includes the final
 * line break in the selection text.
 */
export function normalizeCodeSelection(selection: CodeSelection): CodeSelection {
  const text = selection.text.replace(/\r\n?/g, "\n");
  const { startColumn, endColumn } = selection;
  if (startColumn === undefined || endColumn === undefined) {
    // A terminal line break is a separator, so only a second one retains a blank line.
    const body = text.replace(/\n$/, "");
    return { ...selection, endLine: selection.startLine + body.split("\n").length - 1, text: body };
  }
  const lines = text.split("\n");
  const endsAtNextLine = endColumn === 1 && selection.endLine > selection.startLine;
  const endLine = endsAtNextLine ? selection.endLine - 1 : selection.endLine;
  const lineCount = Math.max(1, endLine - selection.startLine + 1);
  return {
    ...selection,
    endLine,
    text: lines.slice(0, lineCount).join("\n"),
    startColumn,
    endColumn: endsAtNextLine ? 1 : endColumn,
  };
}

export async function codeAnchorFromSelection(selection: CodeSelection): Promise<CodeAnchor> {
  const normalized = normalizeCodeSelection(selection);
  return {
    path: selection.path,
    symbol: null,
    language: null,
    start: normalized.startLine,
    end: normalized.endLine,
    startColumn: normalized.startColumn ?? null,
    endColumn: normalized.endColumn ?? null,
    snippet: utf8Slice(normalized.text, 4000),
    hash: await quoteHash(normalized.text),
  };
}

export interface ResolvedCodeRange {
  start: number;
  end: number;
  /** exact: stored range still matches; moved: snippet found elsewhere; stale: cannot locate. */
  status: "exact" | "moved" | "stale";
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
    Partial<Pick<CodeAnchor, "startColumn" | "endColumn">>,
): ResolvedCodeRange {
  const text = content.replace(/\r\n?/g, "\n");
  const lines = text.split("\n");
  const start = Math.max(1, Math.min(code.start, lines.length));
  const end = Math.max(start, Math.min(code.end, lines.length));
  const snippet = (code.snippet ?? "").replace(/\r\n?/g, "\n");
  const snippetLines = snippet.split("\n");
  const columns = code.startColumn != null && code.endColumn != null;
  if (snippet.trim() && code.start === start && code.end === end) {
    const exact = columns
      ? matchesSelectionColumns(lines, start, end, code.startColumn!, code.endColumn!, snippetLines)
      : lines.slice(start - 1, end).join("\n").trim() === snippet.trim();
    if (exact) {
      return { start, end, status: "exact" };
    }
  }
  if (snippet.trim()) {
    const first = text.indexOf(snippet);
    const unique = first !== -1 && text.indexOf(snippet, first + 1) === -1;
    if (unique) {
      const line = text.slice(0, first).split("\n").length;
      const movedEnd = line + snippetLines.length - 1;
      if (!columns && line === code.start && (movedEnd === code.end || movedEnd === code.end - 1)) {
        return { start: line, end: movedEnd, status: "exact" };
      }
      return { start: line, end: movedEnd, status: "moved" };
    }
  }
  return { start, end, status: "stale" };
}

export type CodeResolution = ResolvedCodeRange | { status: "missing" | "unavailable" };

/** A failed read is not evidence that a file is missing. */
export async function resolveCodeFile(
  code: CodeAnchor,
  read: (path: string) => Promise<{ content: string }>,
  tree?: { truncated: boolean; entries: { kind: string; path: string }[] } | null,
): Promise<CodeResolution> {
  if (tree && !tree.truncated && !tree.entries.some((entry) => entry.kind === "file" && entry.path === code.path)) {
    return { status: "missing" };
  }
  try {
    return resolveCodeRange((await read(code.path)).content, code);
  } catch {
    return { status: "unavailable" };
  }
}
