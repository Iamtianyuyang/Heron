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

/** Remove every region decoration, restoring prose text nodes and keeping KaTeX roots intact. */
export function clearRegionMarks(container: HTMLElement) {
  let removedText = false;
  for (const mark of Array.from(container.querySelectorAll(".theory-region-mark")).reverse()) {
    removedText = removeRegionMark(mark) || removedText;
  }
  if (removedText) {
    container.normalize();
  }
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
 * Remove a region decoration. Text marks are wrapper spans and get unwrapped;
 * formula marks are the existing KaTeX root, so only the decoration classes and
 * dataset entry are removed. Returns true when text nodes were unwrapped.
 */
function removeRegionMark(mark: Element): boolean {
  if (mark.classList.contains("theory-formula-mark")) {
    mark.classList.remove("theory-region-mark", "theory-formula-mark", "is-selected");
    for (const name of Array.from(mark.classList)) {
      if (/^tone-\d+$/.test(name)) {
        mark.classList.remove(name);
      }
    }
    delete (mark as HTMLElement).dataset.regionId;
    return false;
  }
  unwrapMark(mark);
  return true;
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

/**
 * Apply resolved regions over any text DOM (Markdown reader or PDF text layer).
 * Prose is wrapped in `.theory-region-mark` spans; a formula intersecting a
 * region is decorated once at its KaTeX root.
 */
export function applyRegionMarks(
  container: HTMLElement,
  regions: RegionHighlight[],
  selectedId: string | null,
) {
  const previous = appliedSignatures.get(container);
  const wanted = new Map(regions.map((region) => [region.id, region]));
  let removedText = false;
  for (const mark of Array.from(
    container.querySelectorAll<HTMLElement>(".theory-region-mark"),
  )) {
    const id = mark.dataset.regionId ?? "";
    const region = wanted.get(id);
    if (!region || !previous || previous.get(id) !== signature(region)) {
      removedText = removeRegionMark(mark) || removedText;
    }
  }
  if (removedText) {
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

function markFormula(
  formula: HTMLElement,
  tone: number,
  id: string,
  selectedId: string | null,
) {
  // One element cannot carry two region identities. Keep the first region's
  // decoration rather than replacing it and losing that region's color.
  if (formula.classList.contains("theory-region-mark")) {
    return;
  }
  formula.classList.add("theory-region-mark", "theory-formula-mark", `tone-${tone}`);
  formula.dataset.regionId = id;
  if (selectedId === id) {
    formula.classList.add("is-selected");
  }
}

function formulaRootsInRange(container: HTMLElement, range: Range): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(".katex")).filter(
    (formula) => range.intersectsNode(formula),
  );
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
  // KaTeX emits one deeply nested span per symbol. Wrapping those text nodes
  // produces fragmented highlights and can change math layout, so decorate the
  // formula root once and skip its internals.
  for (const formula of formulaRootsInRange(container, range)) {
    markFormula(formula, tone, id, selectedId);
  }
  const walker = container.ownerDocument.createTreeWalker(container, SHOW_TEXT, {
    acceptNode(node) {
      if (!range.intersectsNode(node)) {
        return FILTER_REJECT;
      }
      return node.parentElement?.closest("script, style, noscript, .katex-mathml, .katex")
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
