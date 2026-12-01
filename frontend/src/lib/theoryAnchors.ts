export interface QuoteSnapshot {
  text: string;
  prefix: string;
  suffix: string;
  ordinal: number;
}

export interface ResolvedQuote {
  range: Range;
  ordinal: number;
}

export interface TheorySelection {
  quote: QuoteSnapshot;
  start: QuoteSnapshot;
  end: QuoteSnapshot;
}

interface Segment {
  node: Text;
  start: number;
  end: number;
}

const SHOW_TEXT = 4;
const CONTEXT = 64;
const IGNORED = "script, style, noscript, .katex-mathml, [hidden]";

function textSegments(root: HTMLElement): {
  text: string;
  segments: Segment[];
} {
  const segments: Segment[] = [];
  const walker = root.ownerDocument.createTreeWalker(root, SHOW_TEXT);
  let text = "";
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const value = node.nodeValue ?? "";
    if (!value || node.parentElement?.closest(IGNORED)) {
      continue;
    }
    const start = text.length;
    text += value;
    segments.push({ node: node as Text, start, end: text.length });
  }
  return { text, segments };
}

function positionAt(
  segments: Segment[],
  node: Node,
  offset: number,
): number | null {
  const segment = segments.find((item) => item.node === node);
  if (!segment) {
    return null;
  }
  return (
    segment.start + Math.min(Math.max(offset, 0), segment.node.data.length)
  );
}

function rangeAt(
  segments: Segment[],
  start: number,
  end: number,
): Range | null {
  const startSegment = segments.find(
    (segment) => start >= segment.start && start < segment.end,
  );
  const endSegment = segments.find(
    (segment) => end > segment.start && end <= segment.end,
  );
  if (!startSegment || !endSegment) {
    return null;
  }
  const range = startSegment.node.ownerDocument.createRange();
  range.setStart(startSegment.node, start - startSegment.start);
  range.setEnd(endSegment.node, end - endSegment.start);
  return range;
}

function contextScore(
  text: string,
  start: number,
  end: number,
  prefix: string,
  suffix: string,
): number {
  let score = 0;
  if (prefix) {
    const before = text.slice(Math.max(0, start - prefix.length), start);
    score += before.endsWith(prefix)
      ? prefix.length
      : commonSuffix(before, prefix);
  }
  if (suffix) {
    const after = text.slice(end, end + suffix.length);
    score += after.startsWith(suffix)
      ? suffix.length
      : commonPrefix(after, suffix);
  }
  return score;
}

function commonPrefix(left: string, right: string): number {
  let index = 0;
  while (
    index < left.length &&
    index < right.length &&
    left[index] === right[index]
  ) {
    index += 1;
  }
  return index;
}

function commonSuffix(left: string, right: string): number {
  let index = 0;
  while (
    index < left.length &&
    index < right.length &&
    left[left.length - 1 - index] === right[right.length - 1 - index]
  ) {
    index += 1;
  }
  return index;
}

function occurrence(text: string, needle: string, before: number): number {
  let ordinal = 1;
  let index = text.indexOf(needle);
  while (index !== -1 && index < before) {
    ordinal += 1;
    index = text.indexOf(needle, index + Math.max(needle.length, 1));
  }
  return ordinal;
}

function selectionBounds(
  container: HTMLElement,
  range: Range,
): { text: string; from: number; to: number } | null {
  if (range.collapsed || !range.intersectsNode(container)) {
    return null;
  }
  const { text, segments } = textSegments(container);
  let start = positionAt(segments, range.startContainer, range.startOffset);
  let end = positionAt(segments, range.endContainer, range.endOffset);
  // Selections can start or end on an element boundary or inside hidden math.
  // Snap a missing endpoint to the nearest included text node in the range.
  if (start === null) {
    const first = segments.find((segment) => range.intersectsNode(segment.node));
    start = first ? first.start : null;
  }
  if (end === null) {
    for (let index = segments.length - 1; index >= 0; index -= 1) {
      if (range.intersectsNode(segments[index].node)) {
        end = segments[index].end;
        break;
      }
    }
  }
  if (start === null || end === null || end <= start) {
    return null;
  }
  let from = start;
  let to = end;
  while (from < to && /\s/.test(text[from])) {
    from += 1;
  }
  while (to > from && /\s/.test(text[to - 1])) {
    to -= 1;
  }
  return to > from ? { text, from, to } : null;
}

function buildQuote(text: string, from: number, to: number): QuoteSnapshot {
  const quote = text.slice(from, to);
  return {
    text: quote,
    prefix: text.slice(Math.max(0, from - CONTEXT), from),
    suffix: text.slice(to, Math.min(text.length, to + CONTEXT)),
    ordinal: occurrence(text, quote, from),
  };
}

export function captureQuote(
  container: HTMLElement,
  range: Range,
): QuoteSnapshot | null {
  const bounds = selectionBounds(container, range);
  return bounds ? buildQuote(bounds.text, bounds.from, bounds.to) : null;
}

export function captureRegionAnchors(
  container: HTMLElement,
  range: Range,
): { start: QuoteSnapshot; end: QuoteSnapshot } | null {
  const bounds = selectionBounds(container, range);
  if (!bounds) {
    return null;
  }
  const size = Math.min(60, bounds.to - bounds.from);
  return {
    start: buildQuote(bounds.text, bounds.from, bounds.from + size),
    end: buildQuote(bounds.text, bounds.to - size, bounds.to),
  };
}

export function selectionQuote(container: HTMLElement): QuoteSnapshot | null {
  const selection = container.ownerDocument.defaultView?.getSelection();
  if (!selection || selection.rangeCount === 0) {
    return null;
  }
  return captureQuote(container, selection.getRangeAt(0));
}

/** Visible text backed by the container's text nodes, in reading order. */
export function visibleText(container: HTMLElement): string {
  return textSegments(container).text;
}

/**
 * Resolve a quote only when its context points at exactly one occurrence.
 * Scope boundaries use this after an edit: an ambiguous boundary must ask for
 * review instead of silently picking the first occurrence in the document.
 */
export function resolveQuoteUnique(
  container: HTMLElement,
  quote: Pick<QuoteSnapshot, "text" | "prefix" | "suffix">,
): ResolvedQuote | null {
  if (!quote.text) {
    return null;
  }
  const { text, segments } = textSegments(container);
  const candidates: { start: number; score: number }[] = [];
  let index = text.indexOf(quote.text);
  while (index !== -1) {
    candidates.push({
      start: index,
      score: contextScore(
        text,
        index,
        index + quote.text.length,
        quote.prefix,
        quote.suffix,
      ),
    });
    index = text.indexOf(quote.text, index + Math.max(quote.text.length, 1));
  }
  if (candidates.length === 0) {
    return null;
  }
  const best = Math.max(...candidates.map((candidate) => candidate.score));
  const matching = candidates.filter((candidate) => candidate.score === best);
  if (matching.length !== 1) {
    return null;
  }
  const range = rangeAt(
    segments,
    matching[0].start,
    matching[0].start + quote.text.length,
  );
  return range
    ? { range, ordinal: occurrence(text, quote.text, matching[0].start) }
    : null;
}

/** Offsets of a DOM range in the container's visible text. */
export function rangeOffsets(
  container: HTMLElement,
  range: Range,
): { from: number; to: number } | null {
  const { segments } = textSegments(container);
  const from = positionAt(segments, range.startContainer, range.startOffset);
  const to = positionAt(segments, range.endContainer, range.endOffset);
  return from !== null && to !== null && to > from ? { from, to } : null;
}

/** Build a DOM range from visible-text offsets. */
export function rangeFromOffsets(
  container: HTMLElement,
  from: number,
  to: number,
): Range | null {
  if (to <= from) {
    return null;
  }
  const { segments } = textSegments(container);
  return rangeAt(segments, from, to);
}

/** Capture region start/end anchors for an explicit visible-text offset range. */
export function captureRegionAnchorsAt(
  container: HTMLElement,
  from: number,
  to: number,
): { start: QuoteSnapshot; end: QuoteSnapshot } | null {
  const range = rangeFromOffsets(container, from, to);
  return range ? captureRegionAnchors(container, range) : null;
}

export function resolveQuote(
  container: HTMLElement,
  quote: Pick<QuoteSnapshot, "text" | "prefix" | "suffix" | "ordinal">,
): ResolvedQuote | null {
  if (!quote.text) {
    return null;
  }
  const { text, segments } = textSegments(container);
  const candidates: { start: number; score: number }[] = [];
  let index = text.indexOf(quote.text);
  while (index !== -1) {
    candidates.push({
      start: index,
      score: contextScore(
        text,
        index,
        index + quote.text.length,
        quote.prefix,
        quote.suffix,
      ),
    });
    index = text.indexOf(quote.text, index + Math.max(quote.text.length, 1));
  }
  if (candidates.length === 0) {
    return null;
  }
  const best = Math.max(...candidates.map((candidate) => candidate.score));
  const matching = candidates.filter((candidate) => candidate.score === best);
  // A unique best candidate is already identified by its context. Use the
  // ordinal only to choose between equally good candidates; otherwise a larger
  // ordinal would discard a context-disambiguated quote.
  const chosen = matching.length === 1 ? matching[0] : matching[quote.ordinal - 1];
  if (!chosen) {
    return null;
  }
  const range = rangeAt(
    segments,
    chosen.start,
    chosen.start + quote.text.length,
  );
  if (!range) {
    return null;
  }
  return {
    range,
    ordinal: occurrence(text, quote.text, chosen.start),
  };
}

/**
 * Lowercase, fold whitespace runs to one space, and join hyphenated words
 * (including "self-\nattention" line breaks) so phrases match on both sides.
 * Offsets map back to the original text.
 */
function foldWhitespace(text: string): { text: string; map: number[] } {
  let folded = "";
  const map: number[] = [];
  let pending = -1;
  let join = false;
  for (let index = 0; index < text.length; index += 1) {
    const char = text[index];
    if (char === "-" && folded && /\p{L}/u.test(folded[folded.length - 1])) {
      let next = index + 1;
      while (next < text.length && /\s/.test(text[next])) {
        next += 1;
      }
      if (next < text.length && /\p{L}/u.test(text[next])) {
        pending = -1;
        join = true;
        continue;
      }
    }
    if (/\s/.test(char)) {
      if (!join && pending < 0 && folded) {
        pending = index;
      }
      continue;
    }
    if (pending >= 0) {
      map.push(pending);
      folded += " ";
      pending = -1;
    }
    map.push(index);
    folded += char.toLocaleLowerCase();
    join = false;
  }
  return { text: folded, map };
}

/**
 * Case-insensitive occurrences of a query across the container's visible text,
 * returned as DOM ranges in reading order. Walks the same text nodes as quote
 * resolution, so matches can cross element boundaries inside PDF text layers,
 * and folds whitespace runs so a phrase spanning a PDF line break still matches.
 */
export function findTextRanges(
  root: HTMLElement,
  query: string,
  limit = 200,
): Range[] {
  const needle = foldWhitespace(query).text;
  if (!needle) {
    return [];
  }
  const { text, segments } = textSegments(root);
  const haystack = foldWhitespace(text);
  const ranges: Range[] = [];
  let from = 0;
  while (ranges.length < limit) {
    const at = haystack.text.indexOf(needle, from);
    if (at === -1) {
      break;
    }
    const last = at + needle.length - 1;
    if (last >= haystack.map.length) {
      break;
    }
    const range = rangeAt(segments, haystack.map[at], haystack.map[last] + 1);
    if (range) {
      ranges.push(range);
    }
    from = at + needle.length;
  }
  return ranges;
}

export function normalizeQuote(text: string): string {
  return text.replace(/\r\n?/g, "\n").trim().normalize("NFC");
}

/**
 * Resolve a quote that may differ from the rendered text only in whitespace.
 * Used for AI draft adoption: agents copy text from a plain rendering and may
 * join lines with a different separator. Stored anchors keep using the strict
 * resolver.
 */
export function resolveQuoteLoose(
  container: HTMLElement,
  text: string,
): ResolvedQuote | null {
  const needle = text.replace(/\s+/g, "");
  if (!needle) {
    return null;
  }
  const content = textSegments(container);
  const map: number[] = [];
  let normalized = "";
  for (let index = 0; index < content.text.length; index += 1) {
    const char = content.text[index];
    if (!/\s/.test(char)) {
      normalized += char;
      map.push(index);
    }
  }
  const found = normalized.indexOf(needle);
  if (found === -1) {
    return null;
  }
  const range = rangeAt(
    content.segments,
    map[found],
    map[found + needle.length - 1] + 1,
  );
  return range ? { range, ordinal: 1 } : null;
}

export async function quoteHash(text: string): Promise<string> {
  const bytes = new TextEncoder().encode(normalizeQuote(text));
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  const hex = [...new Uint8Array(digest)]
    .map((value) => value.toString(16).padStart(2, "0"))
    .join("");
  return `sha256:${hex}`;
}
