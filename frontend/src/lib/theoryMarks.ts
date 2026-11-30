import type { TheoryQuoteAnchor } from "./types";
import { resolveQuote } from "./theoryAnchors";

// Numeric DOM constants keep this module usable outside a browser window.
const SHOW_TEXT = 4;
const FILTER_ACCEPT = 1;
const FILTER_REJECT = 2;

export interface RegionHighlight {
  id: string;
  tone: number;
  start: TheoryQuoteAnchor;
  end: TheoryQuoteAnchor;
}

/** Unwrap every region mark, restoring the original text nodes. */
export function clearRegionMarks(container: HTMLElement) {
  for (const mark of Array.from(container.querySelectorAll(".theory-region-mark")).reverse()) {
    unwrapMark(mark);
  }
  container.normalize();
  appliedSignatures.delete(container);
}

function unwrapMark(mark: Element) {
  const parent = mark.parentNode;
  if (!parent) {
    return;
  }
  while (mark.firstChild) {
    parent.insertBefore(mark.firstChild, mark);
  }
  parent.removeChild(mark);
}

/**
 * Signatures of the marks currently applied per container. Re-applying the same
 * regions keeps their spans; only added or changed regions are wrapped again,
 * which keeps PDFs with many regions responsive during adoption.
 */
const appliedSignatures = new WeakMap<HTMLElement, Map<string, string>>();

function signature(region: RegionHighlight): string {
  return [
    region.tone,
    region.start.text,
    region.start.ordinal,
    region.end.text,
    region.end.ordinal,
  ].join("\u0000");
}

/** Wrap each resolved region in `.theory-region-mark` spans; works over any text DOM (Markdown reader or PDF text layer). */
export function applyRegionMarks(
  container: HTMLElement,
  regions: RegionHighlight[],
  selectedId: string | null,
) {
  const previous = appliedSignatures.get(container);
  const wanted = new Map(regions.map((region) => [region.id, region]));
  let removed = false;
  for (const mark of Array.from(
    container.querySelectorAll<HTMLElement>(".theory-region-mark"),
  )) {
    const id = mark.dataset.regionId ?? "";
    const region = wanted.get(id);
    if (!region || !previous || previous.get(id) !== signature(region)) {
      unwrapMark(mark);
      removed = true;
    }
  }
  if (removed) {
    container.normalize();
  }
  const present = new Set(
    Array.from(container.querySelectorAll<HTMLElement>(".theory-region-mark")).map(
      (mark) => mark.dataset.regionId ?? "",
    ),
  );
  const next = new Map<string, string>();
  for (const region of regions) {
    const sig = signature(region);
    if (present.has(region.id)) {
      next.set(region.id, sig);
      continue;
    }
    const start = resolveQuote(container, region.start);
    const end = resolveQuote(container, region.end);
    if (!start || !end) {
      continue;
    }
    const range = container.ownerDocument.createRange();
    range.setStart(start.range.startContainer, start.range.startOffset);
    range.setEnd(end.range.endContainer, end.range.endOffset);
    wrapRange(container, range, region.tone, region.id, selectedId);
    next.set(region.id, sig);
  }
  appliedSignatures.set(container, next);
}

export function setSelectedRegionMark(container: HTMLElement, id: string | null) {
  container.querySelectorAll<HTMLElement>(".theory-region-mark").forEach((mark) => {
    mark.classList.toggle("is-selected", mark.dataset.regionId === id);
  });
}

function wrapTextNode(
  node: Text,
  start: number,
  end: number,
  tone: number,
  id: string,
  selectedId: string | null,
) {
  if (end <= start || !node.data.slice(start, end).trim()) {
    return;
  }
  const selected = start === 0 ? node : node.splitText(start);
  const tail = selected.splitText(Math.min(end - start, selected.length));
  const mark = node.ownerDocument.createElement("span");
  mark.className = `theory-region-mark tone-${tone}`;
  mark.dataset.regionId = id;
  if (selectedId === id) {
    mark.classList.add("is-selected");
  }
  tail.parentNode?.insertBefore(mark, tail);
  mark.appendChild(selected);
}

function wrapRange(
  container: HTMLElement,
  range: Range,
  tone: number,
  id: string,
  selectedId: string | null,
) {
  if (range.collapsed) {
    return;
  }
  const walker = container.ownerDocument.createTreeWalker(container, SHOW_TEXT, {
    acceptNode(node) {
      if (!range.intersectsNode(node)) {
        return FILTER_REJECT;
      }
      return node.parentElement?.closest("script, style, noscript, .katex-mathml")
        ? FILTER_REJECT
        : FILTER_ACCEPT;
    },
  });
  const nodes: Text[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    nodes.push(node as Text);
  }
  for (const node of nodes) {
    let start = 0;
    let end = node.data.length;
    if (node === range.startContainer) {
      start = range.startOffset;
    }
    if (node === range.endContainer) {
      end = range.endOffset;
    }
    wrapTextNode(node, start, end, tone, id, selectedId);
  }
}
