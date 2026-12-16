import { folderFrom } from "./sourceFolders";
import type { CodeAnchor, CodeSelection } from "./types";
import { quoteHash } from "./theoryAnchors";
import { resolveCodeRange, type ResolvedCodeRange } from "./resolveCodeRange";
export { resolveCodeRange, type ResolvedCodeRange } from "./resolveCodeRange";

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

export type CodeResolution = ResolvedCodeRange | { status: "missing" | "unavailable" };

/** A failed read is not evidence that a file is missing. */
export async function resolveCodeFile(
  code: CodeAnchor,
  read: (path: string) => Promise<{ content: string }>,
  tree?: { truncated: boolean; entries: { kind: string; path: string }[] } | null,
): Promise<CodeResolution> {
  if (tree && !tree.truncated && !folderFrom(code.path) && !tree.entries.some((entry) => entry.kind === "file" && entry.path === code.path)) {
    return { status: "missing" };
  }
  try {
    return resolveCodeRange((await read(code.path)).content, code);
  } catch {
    return { status: "unavailable" };
  }
}
