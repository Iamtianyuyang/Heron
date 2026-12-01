import {
  captureRegionAnchorsAt,
  rangeOffsets,
  resolveQuote,
  visibleText,
  type QuoteSnapshot,
} from "./theoryAnchors";

/**
 * The document scope captured when an AI partition request is sent. Draft
 * quotes must land inside this scope after the request, not in any other
 * chapter that happens to contain the same passage.
 */
export interface PartitionScope {
  path: string;
  /** Effective range at request time, in visible-text offsets. */
  from: number;
  to: number;
  /** Boundary anchors used to find that range again after a re-render. */
  start: QuoteSnapshot | null;
  end: QuoteSnapshot | null;
  scoped: boolean;
  truncated: boolean;
  /** Exact rendered text sent for this range, used to detect edits. */
  snapshot: string;
  /** Preserve document identity when the selected text has identical copies. */
  duplicateDocumentSnapshot?: string;
}

export interface ResolvedPartitionScope {
  text: string;
  from: number;
  to: number;
  scoped: boolean;
}

export type PartitionScopeResolution =
  | { resolved: ResolvedPartitionScope; reason: null }
  | { resolved: null; reason: string };

export interface PartitionLocation {
  /** Offset of the first character of the start quote. */
  start: number;
  /** Offset just past the last character of the end quote. */
  end: number;
}

export interface PartitionLocateResult {
  location: PartitionLocation | null;
  reason: string | null;
}

interface Span {
  from: number;
  to: number;
}

function countNonWhitespace(text: string): number {
  return text.replace(/\s+/g, "").length;
}

/** Offset in `text` just past its `count`-th non-whitespace character. */
function nonWhitespaceOffset(text: string, count: number): number {
  let seen = 0;
  for (let index = 0; index < text.length; index += 1) {
    if (!/\s/.test(text[index])) {
      seen += 1;
      if (seen >= count) {
        return index + 1;
      }
    }
  }
  return text.length;
}

/**
 * Capture the request scope. A selection keeps its own start/end anchors; a
 * whole-document request keeps the effective text boundaries, including the
 * truncation point when the prompt could not carry the whole document.
 */
export function capturePartitionScope(
  path: string,
  container: HTMLElement | null,
  selection: Pick<{ start: QuoteSnapshot; end: QuoteSnapshot }, "start" | "end"> | null,
  source: { text: string; scoped: boolean; truncated: boolean },
): PartitionScope {
  const base: PartitionScope = {
    path,
    from: 0,
    to: source.text.length,
    start: null,
    end: null,
    scoped: source.scoped,
    truncated: source.truncated,
    snapshot: "",
  };
  if (!container) {
    return base;
  }
  const visible = visibleText(container);
  if (selection) {
    const start = resolveQuote(container, selection.start);
    const end = resolveQuote(container, selection.end);
    if (start && end) {
      const range = container.ownerDocument.createRange();
      range.setStart(start.range.startContainer, start.range.startOffset);
      range.setEnd(end.range.endContainer, end.range.endOffset);
      const offsets = rangeOffsets(container, range);
      if (offsets) {
        const to = source.truncated
          ? offsets.from + nonWhitespaceOffset(visible.slice(offsets.from, offsets.to), countNonWhitespace(source.text))
          : offsets.to;
        const anchors = captureRegionAnchorsAt(container, offsets.from, to);
        const snapshot = visible.slice(offsets.from, to);
        const duplicate = snapshot && visible.indexOf(snapshot) !== visible.lastIndexOf(snapshot);
        return {
          ...base,
          from: offsets.from,
          to,
          snapshot,
          duplicateDocumentSnapshot: duplicate ? visible : undefined,
          start: anchors?.start ?? null,
          end: anchors?.end ?? null,
        };
      }
    }
    // Keep the selection anchors even when they do not resolve right now.
    // Adoption will ask for review instead of widening to the whole document.
    return {
      ...base,
      from: 0,
      to: 0,
      start: selection.start,
      end: selection.end,
    };
  }
  const to = source.truncated
    ? Math.min(visible.length, nonWhitespaceOffset(visible, countNonWhitespace(source.text)))
    : visible.length;
  const anchors = to > 0 ? captureRegionAnchorsAt(container, 0, to) : null;
  return {
    ...base,
    from: 0,
    to,
    snapshot: visible.slice(0, to).trim(),
    start: anchors?.start ?? null,
    end: anchors?.end ?? null,
  };
}

/**
 * Re-resolve the request scope against the current document. Boundary anchors
 * are resolved only when unique; a missing or ambiguous boundary fails the
 * scope instead of falling back to an offset in another chapter.
 */
export function resolvePartitionScope(
  container: HTMLElement,
  scope: PartitionScope,
  currentPath: string | null,
): PartitionScopeResolution {
  if (!currentPath || currentPath !== scope.path) {
    return { resolved: null, reason: "文档已切换，草稿不再对应当前正文。" };
  }
  const text = visibleText(container);
  const changed = scope.scoped
    ? "选段文字已变化或不再唯一，无法重新确定分区范围。"
    : "文档边界已变化或不再唯一，无法重新确定分区范围。";
  if (scope.duplicateDocumentSnapshot !== undefined && text !== scope.duplicateDocumentSnapshot) {
    return { resolved: null, reason: changed };
  }
  let from = scope.from;
  let to = scope.to;
  if (scope.start && scope.end) {
    const start = resolveQuote(container, scope.start);
    const end = resolveQuote(container, scope.end);
    if (!start || !end) {
      return { resolved: null, reason: changed };
    }
    const range = container.ownerDocument.createRange();
    range.setStart(start.range.startContainer, start.range.startOffset);
    range.setEnd(end.range.endContainer, end.range.endOffset);
    const offsets = rangeOffsets(container, range);
    if (!offsets) {
      return { resolved: null, reason: changed };
    }
    from = offsets.from;
    to = offsets.to;
  } else {
    return { resolved: null, reason: changed };
  }
  if (from < 0 || to <= from || !scope.snapshot || text.slice(from, to) !== scope.snapshot) {
    return { resolved: null, reason: changed };
  }
  // A surviving copy of a deleted selection is not evidence that the original
  // selection moved there. Require its surrounding context to remain intact.
  if (scope.scoped && scope.start && scope.end) {
    const prefix = scope.start.prefix;
    const suffix = scope.end.suffix;
    if ((prefix && text.slice(Math.max(0, from - prefix.length), from) !== prefix) ||
        (suffix && text.slice(to, to + suffix.length) !== suffix)) {
      return { resolved: null, reason: changed };
    }
  }
  return { resolved: { text, from, to, scoped: scope.scoped }, reason: null };
}

interface IndexedText {
  text: string;
  map: number[];
}

/** Strip whitespace while remembering each kept character's original offset. */
function squeeze(text: string): IndexedText {
  let squeezed = "";
  const map: number[] = [];
  for (let index = 0; index < text.length; index += 1) {
    if (!/\s/.test(text[index])) {
      squeezed += text[index];
      map.push(index);
    }
  }
  return { text: squeezed, map };
}

/** All whitespace-tolerant occurrences of `quote`, mapped to original offsets. */
function allSpans(text: string, quote: string): Span[] {
  const needle = quote.replace(/\s+/g, "");
  if (!needle) {
    return [];
  }
  const haystack = squeeze(text);
  const spans: Span[] = [];
  let at = haystack.text.indexOf(needle);
  while (at !== -1) {
    spans.push({
      from: haystack.map[at],
      to: haystack.map[at + needle.length - 1] + 1,
    });
    at = haystack.text.indexOf(needle, at + 1);
  }
  return spans;
}

/**
 * Jointly locate a draft's start and end quotes inside a resolved scope.
 * Each boundary must occur exactly once in scope and the start must precede
 * the end. Anything else is a review reason, never a guessed first match.
 */
export function locatePartitionDraft(
  text: string,
  from: number,
  to: number,
  quote: string,
  endQuote: string,
  scopeName = "文档",
): PartitionLocateResult {
  if (to > text.length) {
    return { location: null, reason: "文档内容已变化，无法重新确定分区范围。" };
  }
  if (from < 0 || to <= from) {
    return { location: null, reason: "分区范围为空，无法定位草稿。" };
  }
  const inside = (span: Span) => span.from >= from && span.to <= to;
  const starts = allSpans(text, quote);
  const ends = allSpans(text, endQuote);
  if (starts.length === 0) {
    return { location: null, reason: "起始引文无法在正文中定位。" };
  }
  if (ends.length === 0) {
    return { location: null, reason: "结束引文无法在正文中定位。" };
  }
  const startsIn = starts.filter(inside);
  if (startsIn.length === 0) {
    return { location: null, reason: `起始引文不在本次分区的${scopeName}内。` };
  }
  if (startsIn.length > 1) {
    return {
      location: null,
      reason: `起始引文在本次分区的${scopeName}内出现 ${startsIn.length} 次，无法唯一确定。`,
    };
  }
  const endsIn = ends.filter(inside);
  if (endsIn.length === 0) {
    return { location: null, reason: `结束引文不在本次分区的${scopeName}内。` };
  }
  if (endsIn.length > 1) {
    return {
      location: null,
      reason: `结束引文在本次分区的${scopeName}内出现 ${endsIn.length} 次，无法唯一确定。`,
    };
  }
  const start = startsIn[0];
  const end = endsIn[0];
  if (start.from === end.from && start.to === end.to) {
    return { location: null, reason: "起始引文与结束引文指向同一处，无法形成区域。" };
  }
  if (start.from >= end.from) {
    return { location: null, reason: "起始引文位于结束引文之后。" };
  }
  return { location: { start: start.from, end: end.to }, reason: null };
}
