import type { CodeAnchor, CodeSelection } from "./types";
import { quoteHash } from "./theoryAnchors";

function utf8Slice(text: string, maxBytes: number): string {
  const bytes = new TextEncoder().encode(text);
  if (bytes.length <= maxBytes) return text;
  let end = maxBytes;
  while (end > 0 && (bytes[end] & 0xc0) === 0x80) end--;
  return new TextDecoder().decode(bytes.slice(0, end));
}

export async function codeAnchorFromSelection(selection: CodeSelection): Promise<CodeAnchor> {
  const text = selection.text.trim();
  return {
    path: selection.path,
    symbol: null,
    language: null,
    start: selection.startLine,
    end: selection.endLine,
    snippet: utf8Slice(text, 4000),
    hash: await quoteHash(text),
  };
}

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
  if (snippet && code.start === start && code.end === end && slice === snippet) {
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
