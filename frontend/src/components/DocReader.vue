<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import "katex/dist/katex.min.css";
import type { DocLink, DocLinkKind } from "../lib/markdown";
import type { TheoryQuoteAnchor } from "../lib/types";
import {
  captureQuote,
  captureRegionAnchors,
  resolveQuote,
  type TheorySelection,
} from "../lib/theoryAnchors";

export interface DocRegionHighlight {
  id: string;
  tone: number;
  start: TheoryQuoteAnchor;
  end: TheoryQuoteAnchor;
}

const props = defineProps<{
  html: string;
  regions?: DocRegionHighlight[];
}>();

const emit = defineEmits<{
  navigate: [link: DocLink];
  selection: [value: TheorySelection | null];
}>();

const root = ref<HTMLElement | null>(null);

const selectedRegion = ref<string | null>(null);

function clearHighlights() {
  const container = root.value;
  if (!container) {
    return;
  }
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

function wrapTextNode(node: Text, start: number, end: number, tone: number, id: string) {
  if (end <= start || !node.data.slice(start, end).trim()) {
    return;
  }
  const selected = start === 0 ? node : node.splitText(start);
  const tail = selected.splitText(Math.min(end - start, selected.length));
  const mark = document.createElement("span");
  mark.className = `theory-region-mark tone-${tone}`;
  mark.dataset.regionId = id;
  if (selectedRegion.value === id) {
    mark.classList.add("is-selected");
  }
  tail.parentNode?.insertBefore(mark, tail);
  mark.appendChild(selected);
}

function wrapRange(range: Range, tone: number, id: string) {
  const container = root.value;
  if (!container || range.collapsed) {
    return;
  }
  const walker = document.createTreeWalker(
    container,
    NodeFilter.SHOW_TEXT,
    {
      acceptNode(node) {
        if ((node.parentElement?.closest("script, style, noscript, .katex-mathml")) !== null) {
          return NodeFilter.FILTER_REJECT;
        }
        return range.intersectsNode(node)
          ? NodeFilter.FILTER_ACCEPT
          : NodeFilter.FILTER_REJECT;
      },
    },
  );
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
    wrapTextNode(node, start, end, tone, id);
  }
}

function applyHighlights() {
  const container = root.value;
  if (!container) {
    return;
  }
  clearHighlights();
  for (const region of props.regions ?? []) {
    const start = resolveQuote(container, region.start);
    const end = resolveQuote(container, region.end);
    if (!start || !end) {
      continue;
    }
    const range = document.createRange();
    range.setStart(start.range.startContainer, start.range.startOffset);
    range.setEnd(end.range.endContainer, end.range.endOffset);
    wrapRange(range, region.tone, region.id);
  }
}

function setSelectedRegion(id: string | null) {
  selectedRegion.value = id;
  root.value?.querySelectorAll<HTMLElement>(".theory-region-mark").forEach((mark) => {
    mark.classList.toggle("is-selected", mark.dataset.regionId === id);
  });
}

const kinds = new Set<DocLinkKind>([
  "external",
  "anchor",
  "doc",
  "code",
  "project",
  "missing",
]);

function numberAttribute(value: string | undefined): number | null {
  if (!value) {
    return null;
  }
  const parsed = Number.parseInt(value, 10);
  return Number.isFinite(parsed) ? parsed : null;
}

function onClick(event: MouseEvent) {
  const anchor = (event.target as Element | null)?.closest("a");
  if (!anchor) {
    return;
  }
  const rawKind = anchor.dataset.docKind;
  if (!rawKind || !kinds.has(rawKind as DocLinkKind)) {
    return;
  }
  const kind = rawKind as DocLinkKind;
  if (kind === "external") {
    return;
  }
  event.preventDefault();
  emit("navigate", {
    href: anchor.getAttribute("href") ?? "",
    kind,
    path: anchor.dataset.docPath ?? null,
    anchor: anchor.dataset.docAnchor ?? null,
    startLine: numberAttribute(anchor.dataset.docStart),
    endLine: numberAttribute(anchor.dataset.docEnd),
    missing: anchor.dataset.docMissing === "true",
  });
}

let selectionFrame = 0;

function updateSelection() {
  selectionFrame = 0;
  const container = root.value;
  const selection = container?.ownerDocument.defaultView?.getSelection();
  if (
    !container ||
    !selection ||
    selection.rangeCount === 0 ||
    !selection.anchorNode ||
    !container.contains(selection.anchorNode)
  ) {
    emit("selection", null);
    return;
  }
  const range = selection.getRangeAt(0);
  const quote = captureQuote(container, range);
  const anchors = quote ? captureRegionAnchors(container, range) : null;
  emit(
    "selection",
    quote && anchors ? { quote, start: anchors.start, end: anchors.end } : null,
  );
}

function scheduleSelection() {
  if (selectionFrame) {
    return;
  }
  selectionFrame = window.requestAnimationFrame(updateSelection);
}

onMounted(() => {
  document.addEventListener("selectionchange", scheduleSelection);
  void nextTick(applyHighlights);
});

watch(
  () => props.regions,
  () => void nextTick(applyHighlights),
  { deep: true },
);
watch(
  () => props.html,
  () => void nextTick(applyHighlights),
);

onBeforeUnmount(() => {
  clearHighlights();
  document.removeEventListener("selectionchange", scheduleSelection);
  if (selectionFrame) {
    window.cancelAnimationFrame(selectionFrame);
  }
});

function scrollToAnchor(anchor: string): boolean {
  if (!root.value || !anchor) {
    return false;
  }
  const target = root.value.querySelector<HTMLElement>(
    `#${CSS.escape(anchor)}`,
  );
  if (!target) {
    return false;
  }
  target.scrollIntoView({ block: "start", inline: "nearest" });
  return true;
}

function scrollToQuote(quote: TheoryQuoteAnchor): boolean {
  if (!root.value) {
    return false;
  }
  const resolved = resolveQuote(root.value, quote);
  if (!resolved) {
    return false;
  }
  const element = resolved.range.startContainer.parentElement;
  const block = element?.closest(
    "p, li, h1, h2, h3, h4, h5, h6, blockquote, td, th",
  );
  if (!block) {
    return false;
  }
  block.scrollIntoView({ block: "center", inline: "nearest" });
  block.classList.add("is-quote-target");
  window.setTimeout(() => block.classList.remove("is-quote-target"), 1600);
  return true;
}

function quoteResolves(quote: TheoryQuoteAnchor): boolean {
  return Boolean(root.value && resolveQuote(root.value, quote));
}

defineExpose({ scrollToAnchor, scrollToQuote, quoteResolves, setSelectedRegion });
</script>

<template>
  <article
    ref="root"
    class="markdown doc-markdown"
    role="document"
    @click="onClick"
    @mouseup="scheduleSelection"
    @keyup="scheduleSelection"
    v-html="html"
  />
</template>

<style scoped>
.doc-markdown :deep(.is-quote-target) {
  background: var(--accent-soft);
  box-shadow: 0 0 0 1px var(--accent-line);
}

.doc-markdown {
  max-width: 800px;
  margin: 0 auto;
  color: var(--body);
  font-size: 14.5px;
  line-height: 1.75;
  overflow-wrap: break-word;
}

.doc-markdown :deep(h1) {
  margin: 0 0 18px;
  color: var(--ink-strong);
  font-size: 26px;
  font-weight: 600;
  line-height: 1.25;
  letter-spacing: -0.015em;
}

.doc-markdown :deep(h2) {
  margin: 30px 0 10px;
  padding-top: 16px;
  border-top: 1px solid var(--line);
  color: var(--ink-strong);
  font-size: 19px;
  font-weight: 650;
  line-height: 1.35;
}

.doc-markdown :deep(h2:first-of-type) {
  padding-top: 0;
  border-top: 0;
}

.doc-markdown :deep(h3) {
  margin: 22px 0 8px;
  color: var(--ink);
  font-size: 16px;
  font-weight: 650;
  line-height: 1.4;
}

.doc-markdown :deep(h4) {
  margin: 18px 0 6px;
  color: var(--ink);
  font-size: 14.5px;
  font-weight: 650;
  line-height: 1.45;
}

.doc-markdown :deep(h5),
.doc-markdown :deep(h6) {
  margin: 16px 0 6px;
  color: var(--muted);
  font-size: 14px;
  font-weight: 650;
}

.doc-markdown :deep(p) {
  margin: 0 0 14px;
}

.doc-markdown :deep(strong) {
  color: var(--ink-strong);
  font-weight: 650;
}

.doc-markdown :deep(ul),
.doc-markdown :deep(ol) {
  margin: 0 0 14px;
  padding-left: 24px;
}

.doc-markdown :deep(li) {
  margin: 0 0 5px;
}

.doc-markdown :deep(li > p) {
  margin: 0 0 6px;
}

.doc-markdown :deep(a) {
  color: var(--accent);
  text-decoration: underline;
  text-decoration-thickness: 1px;
  text-decoration-color: var(--accent-line);
  text-underline-offset: 3px;
}

.doc-markdown :deep(a:hover) {
  text-decoration-color: var(--accent);
}

.doc-markdown :deep(.doc-link[data-doc-missing="true"]) {
  color: var(--danger);
  text-decoration-style: dashed;
}

.doc-markdown :deep(.doc-heading-anchor) {
  margin-left: 7px;
  color: var(--faint);
  font-weight: 400;
  text-decoration: none;
  opacity: 0;
  transition: opacity 120ms ease;
}

.doc-markdown :deep(h1:hover .doc-heading-anchor),
.doc-markdown :deep(h2:hover .doc-heading-anchor),
.doc-markdown :deep(h3:hover .doc-heading-anchor),
.doc-markdown :deep(h4:hover .doc-heading-anchor),
.doc-markdown :deep(h5:hover .doc-heading-anchor),
.doc-markdown :deep(h6:hover .doc-heading-anchor),
.doc-markdown :deep(h1:focus-within .doc-heading-anchor),
.doc-markdown :deep(h2:focus-within .doc-heading-anchor),
.doc-markdown :deep(h3:focus-within .doc-heading-anchor),
.doc-markdown :deep(h4:focus-within .doc-heading-anchor),
.doc-markdown :deep(h5:focus-within .doc-heading-anchor),
.doc-markdown :deep(h6:focus-within .doc-heading-anchor) {
  opacity: 0.6;
}

.doc-markdown :deep(code) {
  padding: 1px 5px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--ink);
  font: 12.5px/1.6 var(--mono);
}

.doc-markdown :deep(pre) {
  max-width: 100%;
  margin: 0 0 16px;
  padding: 12px 14px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: var(--shell);
}

.doc-markdown :deep(pre code) {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--body);
  font-size: 12.5px;
  line-height: 1.65;
  white-space: pre;
}

.doc-markdown :deep(blockquote) {
  margin: 0 0 16px;
  padding: 2px 0 2px 16px;
  border-left: 3px solid var(--accent-line);
  color: var(--muted);
}

.doc-markdown :deep(blockquote > p:last-child) {
  margin-bottom: 0;
}

.doc-markdown :deep(hr) {
  margin: 28px 0;
  border: 0;
  border-top: 1px solid var(--line);
}

.doc-markdown :deep(.table-scroll) {
  max-width: 100%;
  margin: 0 0 16px;
  overflow-x: auto;
}

.doc-markdown :deep(.table-scroll table) {
  width: 100%;
  margin: 0;
  border-collapse: collapse;
  font-size: 13px;
}

.doc-markdown :deep(th),
.doc-markdown :deep(td) {
  padding: 6px 9px;
  border: 1px solid var(--line);
  text-align: left;
  vertical-align: top;
}

.doc-markdown :deep(th) {
  background: var(--shell);
  color: var(--ink);
  font-weight: 600;
}

.doc-markdown :deep(img) {
  max-width: 100%;
  height: auto;
  border-radius: 4px;
}

.doc-markdown :deep(.math-block) {
  max-width: 100%;
  margin: 18px 0 20px;
  padding: 14px 16px;
  overflow-x: auto;
  overflow-y: hidden;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: #fbfcfc;
  font-size: 1.02em;
  overscroll-behavior-x: contain;
}

.doc-markdown :deep(.math-block .katex-display) {
  margin: 0;
}

.doc-markdown :deep(.math-block .katex-display > .katex) {
  display: inline-block;
  min-width: 100%;
  text-align: center;
}

.doc-markdown :deep(.math-inline) {
  white-space: nowrap;
}

.doc-markdown :deep(.katex-error) {
  display: inline-block;
  max-width: 100%;
  padding: 2px 4px;
  border-radius: 3px;
  background: var(--danger-soft);
  color: var(--danger);
  font: 12.5px/1.5 var(--mono);
  white-space: pre-wrap;
  word-break: break-word;
}

.doc-markdown :deep([id]) {
  scroll-margin-top: 12px;
}

@container (max-width: 560px) {
  .doc-markdown {
    font-size: 14px;
  }

  .doc-markdown :deep(h1) {
    font-size: 23px;
  }

  .doc-markdown :deep(h2) {
    margin-top: 26px;
    font-size: 17.5px;
  }

  .doc-markdown :deep(h3) {
    font-size: 15.5px;
  }

  .doc-markdown :deep(.math-block) {
    margin: 14px 0 16px;
    padding: 10px;
  }

  .doc-markdown :deep(pre) {
    padding: 10px 12px;
  }

  .doc-markdown :deep(.doc-heading-anchor) {
    opacity: 0.35;
  }
}

@media (prefers-reduced-motion: reduce) {
  .doc-markdown :deep(.doc-heading-anchor) {
    transition: none;
  }
}
</style>
