import type { TheoryQuoteAnchor } from "./types";
import { resolveQuote } from "./theoryAnchors";

// Numeric DOM constants keep this module usable outside a browser window.
const SHOW_TEXT = 4;
const FILTER_ACCEPT = 1;
const FILTER_REJECT = 2;
const TONE_CLASS = /^tone-\d+$/;

export interface RegionHighlight {
  id: string;
  tone: number;
  start: TheoryQuoteAnchor;
  end: TheoryQuoteAnchor;
}

/** Remove every region decoration, restoring prose text nodes and keeping KaTeX roots intact. */
// The PDF reader also hosts Vue Teleports (resize handles, annotations
// and comparisons). Normalizing the entire tree removes their empty text
// anchors and leaves fragments impossible to unmount when navigating back.
function normalizeTextLayers(container: HTMLElement) {
  if (container.classList.contains("pdf-pages") || container.classList.contains("pdf-page")) {
    for (const layer of container.querySelectorAll(".pdf-text")) layer.normalize();
  } else {
    container.normalize();
  }
}

export function clearRegionMarks(container: HTMLElement) {
  let removedText = false;
  for (const mark of Array.from(container.querySelectorAll(".theory-region-mark")).reverse()) {
    removedText = removeRegionMark(mark) || removedText;
  }
  if (removedText) {
    normalizeTextLayers(container);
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

function toneClass(mark: Element): number | null {
  const name = Array.from(mark.classList).find((value) => TONE_CLASS.test(value));
  if (!name) {
    return null;
  }
  const tone = Number.parseInt(name.slice("tone-".length), 10);
  return Number.isFinite(tone) ? tone : null;
}

function removeToneClasses(mark: Element) {
  for (const name of Array.from(mark.classList)) {
    if (TONE_CLASS.test(name)) {
      mark.classList.remove(name);
    }
  }
}

/**
 * Remove a region decoration. Text marks are wrapper spans and get unwrapped;
 * formula marks are the existing KaTeX root, so only the decoration classes and
 * owner datasets are removed. Returns true when text nodes were unwrapped.
 */
function removeRegionMark(mark: Element): boolean {
  if (mark.classList.contains("theory-formula-mark")) {
    mark.classList.remove("theory-region-mark", "theory-formula-mark", "is-selected");
    removeToneClasses(mark);
    const element = mark as HTMLElement;
    delete element.dataset.regionId;
    delete element.dataset.regionIds;
    delete element.dataset.regionTones;
    return false;
  }
  unwrapMark(mark);
  return true;
}

function formulaOwners(mark: Element): Map<string, number> {
  const owners = new Map<string, number>();
  if (!mark.classList.contains("theory-formula-mark")) {
    return owners;
  }
  const element = mark as HTMLElement;
  let ids: string[] = [];
  if (element.dataset.regionIds) {
    try {
      const parsed: unknown = JSON.parse(element.dataset.regionIds);
      if (Array.isArray(parsed)) {
        ids = parsed.filter(
          (id): id is string => typeof id === "string" && id.length > 0,
        );
      }
    } catch {
      ids = [];
    }
  }
  if (ids.length === 0 && element.dataset.regionId) {
    ids = [element.dataset.regionId];
  }
  let tones: Record<string, unknown> = {};
  if (element.dataset.regionTones) {
    try {
      const parsed: unknown = JSON.parse(element.dataset.regionTones);
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        tones = parsed as Record<string, unknown>;
      }
    } catch {
      tones = {};
    }
  }
  const fallbackTone = toneClass(mark) ?? 0;
  for (const id of new Set(ids)) {
    const stored = tones[id];
    owners.set(
      id,
      typeof stored === "number" && Number.isFinite(stored) ? stored : fallbackTone,
    );
  }
  return owners;
}

/**
 * Owner ids of a shared formula mark, sorted ascending. Falls back to the
 * single `data-region-id` for old or single-owner decorations.
 */
export function formulaOwnerIds(mark: Element): string[] {
  if (!mark.classList.contains("theory-formula-mark")) {
    return [];
  }
  return [...formulaOwners(mark).keys()].sort();
}

function writeFormulaMark(
  mark: Element,
  owners: Map<string, number>,
  selectedId: string | null,
) {
  const element = mark as HTMLElement;
  const ids = [...owners.keys()].sort();
  if (ids.length === 0) {
    removeRegionMark(mark);
    return;
  }
  const visible = selectedId && owners.has(selectedId) ? selectedId : ids[0];
  element.classList.add("theory-region-mark", "theory-formula-mark");
  removeToneClasses(element);
  element.classList.add(`tone-${owners.get(visible)}`);
  element.dataset.regionIds = JSON.stringify(ids);
  element.dataset.regionTones = JSON.stringify(
    Object.fromEntries(ids.map((id) => [id, owners.get(id)])),
  );
  element.dataset.regionId = visible;
  element.classList.toggle(
    "is-selected",
    selectedId !== null && owners.has(selectedId),
  );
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

export function markIds(mark: HTMLElement): string[] {
  if (mark.classList.contains("theory-formula-mark")) {
    return formulaOwnerIds(mark);
  }
  const id = mark.dataset.regionId;
  return id ? [id] : [];
}

/**
 * Apply resolved regions over any text DOM (Markdown reader or PDF text layer).
 * Prose is wrapped in `.theory-region-mark` spans; a formula intersecting one or
 * more regions is decorated once at its KaTeX root.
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
    if (mark.classList.contains("theory-formula-mark")) {
      const survivors = new Map<string, number>();
      for (const ownerId of formulaOwners(mark).keys()) {
        const region = wanted.get(ownerId);
        if (!region) {
          continue;
        }
        // Keep a decoration only when the last applied signature still
        // matches; an untracked container is re-resolved from its quotes.
        if (!previous || previous.get(ownerId) !== signature(region)) {
          continue;
        }
        survivors.set(ownerId, region.tone);
      }
      if (survivors.size === 0) {
        removeRegionMark(mark);
      } else {
        writeFormulaMark(mark, survivors, selectedId);
      }
      continue;
    }
    const id = mark.dataset.regionId ?? "";
    const region = wanted.get(id);
    if (!region || !previous || previous.get(id) !== signature(region)) {
      removedText = removeRegionMark(mark) || removedText;
    }
  }
  if (removedText) {
    normalizeTextLayers(container);
  }
  const present = new Set<string>();
  for (const mark of container.querySelectorAll<HTMLElement>(".theory-region-mark")) {
    for (const id of markIds(mark)) {
      present.add(id);
    }
  }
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
    if (mark.classList.contains("theory-formula-mark")) {
      const owners = formulaOwners(mark);
      if (owners.size === 0) {
        removeRegionMark(mark);
        return;
      }
      writeFormulaMark(mark, owners, id);
      return;
    }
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
  const owners = formulaOwners(formula);
  owners.set(id, tone);
  writeFormulaMark(formula, owners, selectedId);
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
