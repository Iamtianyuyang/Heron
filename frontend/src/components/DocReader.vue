<script setup lang="ts">
import { inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { BridgeKey } from "../lib/bridge";
import { readAssets,fillImages } from "../lib/writingAssets";
import "katex/dist/katex.min.css";
import type { DocLink, DocLinkKind } from "../lib/markdown";
import type { TheoryQuoteAnchor } from "../lib/types";
import {
  applyRegionMarks,
  clearRegionMarks,
  setSelectedRegionMark,
  type RegionHighlight,
} from "../lib/theoryMarks";
import {
  captureQuote,
  captureRegionAnchors,
  resolveQuote,
  type TheorySelection,
} from "../lib/theoryAnchors";

export type DocRegionHighlight = RegionHighlight;

const props = defineProps<{
  html: string;
  regions?: RegionHighlight[];
}>();

const emit = defineEmits<{
  navigate: [link: DocLink];
  selection: [value: TheorySelection | null];
}>();

const root = ref<HTMLElement | null>(null);
const assetsBridge = inject(BridgeKey, null);
watch([root, () => props.html], async ([container, html], _, onCleanup) => {
  if (!container || !assetsBridge?.readProjectBinaryFile || !html.includes("data-figure")) return;
  let stale=false;
  onCleanup(()=>{stale=true;});
  await nextTick();
  if(stale)return;
  const paths=Array.from(container.querySelectorAll<HTMLImageElement>("img[data-figure]"),img=>img.dataset.figure!);
  try {
    const {assets}=await readAssets(assetsBridge,paths);
    if(!stale)fillImages(container,assets);
  } catch {
    if(!stale)fillImages(container,{});
  }
},{flush:"post"});

const selectedRegion = ref<string | null>(null);

function applyHighlights() {
  const container = root.value;
  if (!container) {
    return;
  }
  applyRegionMarks(container, props.regions ?? [], selectedRegion.value);
}

function setSelectedRegion(id: string | null) {
  selectedRegion.value = id;
  if (root.value) {
    setSelectedRegionMark(root.value, id);
  }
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
const quoteTimers = new Set<number>();

function flashQuoteTarget(element: Element) {
  element.classList.add("is-quote-target");
  const timer = window.setTimeout(() => {
    quoteTimers.delete(timer);
    element.classList.remove("is-quote-target");
  }, 1600);
  quoteTimers.add(timer);
}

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
  if (root.value) {
    clearRegionMarks(root.value);
  }
  document.removeEventListener("selectionchange", scheduleSelection);
  if (selectionFrame) {
    window.cancelAnimationFrame(selectionFrame);
  }
  for (const timer of quoteTimers) {
    window.clearTimeout(timer);
  }
  quoteTimers.clear();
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
    "p, li, h1, h2, h3, h4, h5, h6, blockquote, td, th, .math-block",
  );
  if (!block) {
    return false;
  }
  block.scrollIntoView({ block: "center", inline: "nearest" });
  flashQuoteTarget(block);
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
  max-width: var(--reading-measure);
  margin: 0 auto;
  color: var(--body);
  font-size: var(--prose-size);
  line-height: var(--prose-leading);
  overflow-wrap: break-word;
}

.doc-markdown :deep(h1) {
  margin: 0 0 18px;
  color: var(--ink-strong);
  font-size: var(--type-title);
  font-weight: 600;
  line-height: var(--line-title);
  letter-spacing: -0.015em;
}

.doc-markdown :deep(h2) {
  margin: 30px 0 10px;
  padding-top: 16px;
  border-top: 1px solid var(--line);
  color: var(--ink-strong);
  font-size: var(--type-heading);
  font-weight: 600;
  line-height: var(--line-prose);
}

.doc-markdown :deep(h2:first-of-type) {
  padding-top: 0;
  border-top: 0;
}

.doc-markdown :deep(h3) {
  margin: 22px 0 8px;
  color: var(--ink);
  font-size: var(--type-section);
  font-weight: 600;
  line-height: var(--line-section);
}

.doc-markdown :deep(h4) {
  margin: 18px 0 6px;
  color: var(--ink);
  font-size: var(--type-prose);
  font-weight: 600;
  line-height: 1.45;
}

.doc-markdown :deep(h5),
.doc-markdown :deep(h6) {
  margin: 16px 0 6px;
  color: var(--muted);
  font-size: var(--type-label);
  font-weight: 600;
}

.doc-markdown :deep(p) {
  margin: 0 0 14px;
}

.doc-markdown :deep(strong) {
  color: var(--ink-strong);
  font-weight: 600;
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
  display: inline-flex;
  align-items: center;
  vertical-align: middle;
  margin-left: 7px;
  color: var(--accent);
  text-decoration: none;
  opacity: 0;
  transition: opacity var(--motion-hover, 160ms) var(--ease-out, ease);
}

.doc-markdown :deep(:is(h1, h2, h3, h4, h5, h6):hover .doc-heading-anchor),
.doc-markdown :deep(.doc-heading-anchor:focus-visible) {
  opacity: 1;
}

.doc-markdown :deep(code) {
  padding: 1px 5px;
  border: 0;
  border-radius: 4px;
  background: var(--shell-strong);
  color: var(--ink);
  font: var(--type-ui)/1.6 var(--mono);
}

.doc-markdown :deep(pre) {
  max-width: 100%;
  margin: 0 0 16px;
  padding: 12px 14px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: var(--radius-control);
  background: var(--shell);
}

.doc-markdown :deep(pre code) {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--body);
  font-size: var(--type-ui);
  line-height: 1.65;
  white-space: pre;
}

.doc-markdown :deep(p),
.doc-markdown :deep(li) {
  text-wrap: pretty;
}

.doc-markdown :deep(blockquote) {
  margin: 0 0 18px;
  padding: 4px 0 4px 16px;
  border-left: 1px solid var(--accent-line);
  background: transparent;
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
  font-size: var(--type-ui);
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
  margin: 22px 0 24px;
  padding: 4px 0;
  overflow-x: auto;
  overflow-y: hidden;
  border: 0;
  border-radius: var(--radius-control);
  background: transparent;
  font-size: 1.04em;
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
  font: var(--type-ui)/1.5 var(--mono);
  white-space: pre-wrap;
  word-break: break-word;
}

.doc-markdown :deep([id]) {
  scroll-margin-top: 12px;
}

@container (max-width: 560px) {
  .doc-markdown :deep(.math-block) {
    margin: 14px 0 16px;
    padding: 10px;
  }

  .doc-markdown :deep(pre) {
    padding: 10px 12px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .doc-markdown :deep(.doc-heading-anchor) {
    transition: none;
  }
}
</style>
