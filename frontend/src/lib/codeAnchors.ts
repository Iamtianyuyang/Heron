import type { CodeAnchor } from "./types";

export interface ResolvedCodeRange {
  start: number;
  end: number;
  /** exact: stored range still matches; moved: snippet found elsewhere; stale: cannot locate. */
  status: "exact" | "moved" | "stale";
}

/**
 * Locate a stored code anchor in the current file text. The stored range is
 * tried first; when lines shifted, a unique snippet match gives the new range.
 * Ambiguous snippets are stale instead of guessing.
 */
export function resolveCodeRange(
  content: string,
  code: Pick<CodeAnchor, "start" | "end" | "snippet">,
): ResolvedCodeRange {
  const text = content.replace(/\r\n?/g, "\n");
  const lines = text.split("\n");
  const start = Math.max(1, Math.min(code.start, lines.length));
  const end = Math.max(start, Math.min(code.end, lines.length));
  const slice = lines.slice(start - 1, end).join("\n").trim();
  const snippet = code.snippet.trim();
  if (snippet && slice === snippet) {
    return { start, end, status: "exact" };
  }
  if (snippet) {
    const first = text.indexOf(snippet);
    if (first !== -1 && text.indexOf(snippet, first + 1) === -1) {
      const line = text.slice(0, first).split("\n").length;
      const count = snippet.split("\n").length;
      return { start: line, end: line + count - 1, status: "moved" };
    }
  }
  return { start, end, status: "stale" };
}
