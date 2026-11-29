import type { TheoryQuoteAnchor } from "./types";
import { resolveQuote } from "./theoryAnchors";

export interface RegionHighlight {
  id: string;
  tone: number;
  start: TheoryQuoteAnchor;
  end: TheoryQuoteAnchor;
}

/** Unwrap every region mark, restoring the original text nodes. */
export function clearRegionMarks(container: HTMLElement) {
  for (const mark of Array.from(container.querySelectorAll(".theory-region-mark")).reverse()) {
    const parent = mark.parentNode;
    if (!parent) {
      continue;
    }
    while (mark.firstChild) {
      parent.insertBefore(mark.firstChild, mark);
    }
    parent.removeChild(mark);
  }
  container.normalize();
}

/** Wrap each resolved region in `.theory-region-mark` spans; works over any text DOM (Markdown reader or PDF text layer). */
export function applyRegionMarks(
  container: HTMLElement,
  regions: RegionHighlight[],
  selectedId: string | null,
) {
  clearRegionMarks(container);
  for (const region of regions) {
    const start = resolveQuote(container, region.start);
    const end = resolveQuote(container, region.end);
    if (!start || !end) {
      continue;
    }
    const range = document.createRange();
    range.setStart(start.range.startContainer, start.range.startOffset);
    range.setEnd(end.range.endContainer, end.range.endOffset);
    wrapRange(container, range, region.tone, region.id, selectedId);
  }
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
  const mark = document.createElement("span");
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
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT, {
    acceptNode(node) {
      if ((node.parentElement?.closest("script, style, noscript, .katex-mathml")) !== null) {
        return NodeFilter.FILTER_REJECT;
      }
      return range.intersectsNode(node)
        ? NodeFilter.FILTER_ACCEPT
        : NodeFilter.FILTER_REJECT;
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
