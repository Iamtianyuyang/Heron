import type { CodeAnchor } from "./types";
import type { ResolvedCodeRange } from "./resolveCodeRange";

interface Columns { startColumn: number; endColumn: number }

interface DraftRange { start:number; end:number; columns?:Columns }

/** Only distinct single-line parameter selections can share a reviewed line. */
export function draftRangesOverlap(a:DraftRange, b:DraftRange) {
  if (a.start>b.end || b.start>a.end) return false;
  if (a.start!==a.end || b.start!==b.end || !a.columns || !b.columns) return true;
  return a.columns.startColumn<b.columns.endColumn && b.columns.startColumn<a.columns.endColumn;
}

/**
 * The resolver reports changed columns only. Recover stable columns, verify
 * the exact selected text, and preserve the legacy end-of-line sentinel.
 * Undefined denotes a line anchor. Null denotes an unusable partial anchor.
 */
export function verifiedColumns(
  excerpt: string, code: Pick<CodeAnchor,"snippet"|"startColumn"|"endColumn"|"symbol">,
  resolved: ResolvedCodeRange,
): (Columns & {selection:string}) | undefined | null {
  if (code.startColumn == null && code.endColumn == null) return;
  if (code.startColumn == null || code.endColumn == null || resolved.status === "stale") return null;
  const snippet = (code.snippet ?? "").replace(/\r\n?/g,"\n");
  if (!snippet.trim()) return null;
  const lastStart = excerpt.lastIndexOf("\n")+1;
  const firstEnd = excerpt.indexOf("\n");
  let startColumn = resolved.startColumn ?? code.startColumn;
  let endColumn = resolved.endColumn ?? code.endColumn;
  if (endColumn === 1) endColumn = excerpt.length-lastStart+1;
  // A uniquely resolved multiline selection may have shifted horizontally.
  // Only use a position whose entire selection is still present.
  if (resolved.status === "moved" && resolved.startColumn == null) {
    const at = excerpt.indexOf(snippet);
    if (at !== -1 && at === excerpt.lastIndexOf(snippet)) {
      startColumn = at+1;
      endColumn = at+snippet.length-lastStart+1;
    }
  }
  if (!Number.isSafeInteger(startColumn) || !Number.isSafeInteger(endColumn) ||
      startColumn < 1 || startColumn > (firstEnd < 0 ? excerpt.length : firstEnd)+1 ||
      endColumn < 1 || endColumn > excerpt.length-lastStart+1 ||
      excerpt.slice(startColumn-1,lastStart+endColumn-1) !== snippet) return null;
  // Monaco supplies columns for full lines too. Retain normal block editing
  // unless the whole selection is itself a named parameter.
  if (excerpt===snippet && code.symbol!==snippet) return;
  return {startColumn, endColumn, selection:snippet};
}

/** Draft packets still carry complete lines for conflict detection. */
export function keepsOutsideSelection(before:string, after:string, columns:Columns) {
  const left = before.slice(0,columns.startColumn-1);
  const right = before.slice(before.lastIndexOf("\n")+columns.endColumn);
  return after.length >= left.length+right.length &&
    after.startsWith(left) && after.endsWith(right) &&
    (before.includes("\n") || !/[\r\n]/.test(after));
}
