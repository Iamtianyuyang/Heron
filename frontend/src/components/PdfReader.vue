<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  getDocument,
  GlobalWorkerOptions,
  TextLayer,
  type PDFDocumentLoadingTask,
  type PDFDocumentProxy,
} from "pdfjs-dist";
import workerSrc from "pdfjs-dist/build/pdf.worker.min.mjs?url";
import { bookmarkPageIndex, flattenPdfBookmarks, resolvePdfBookmarks, type PdfBookmark } from "../lib/pdfBookmarks";
import { clampPdfZoom, rememberedZoom, rememberZoom } from "../lib/pdfZoom";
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

GlobalWorkerOptions.workerSrc = workerSrc;

const props = defineProps<{
  data: string;
  name: string;
  regions?: RegionHighlight[];
}>();

const emit = defineEmits<{
  selection: [value: TheorySelection | null];
  bookmarks: [value: PdfBookmark[]];
  page: [value: { page: number; count: number }];
  "open-url": [url: string];
}>();

const scrollEl = ref<HTMLElement | null>(null);
const pagesEl = ref<HTMLElement | null>(null);
const error = ref<string | null>(null);
const loading = ref(true);
const selectedRegion = ref<string | null>(null);
const zoom = ref(rememberedZoom());
let zoomTimer = 0;

let pdf: PDFDocumentProxy | null = null;
let loadingTask: PDFDocumentLoadingTask | null = null;
let observer: IntersectionObserver | null = null;
let loadToken = 0;
const canvasRendered = new Set<number>();

function base64ToBytes(value: string): Uint8Array {
  const binary = atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

async function renderCanvas(pageIndex: number, wrapper: HTMLElement) {
  if (!pdf || canvasRendered.has(pageIndex)) {
    return;
  }
  canvasRendered.add(pageIndex);
  const page = await pdf.getPage(pageIndex + 1);
  const scale = wrapper.dataset.scale ? Number(wrapper.dataset.scale) : 1;
  const viewport = page.getViewport({ scale });
  const canvas = wrapper.querySelector("canvas");
  if (!canvas) {
    return;
  }
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = Math.floor(viewport.width * ratio);
  canvas.height = Math.floor(viewport.height * ratio);
  canvas.style.width = `${viewport.width}px`;
  canvas.style.height = `${viewport.height}px`;
  const context = canvas.getContext("2d");
  if (!context) {
    return;
  }
  try {
    await page.render({
      canvas,
      canvasContext: context,
      viewport,
      transform: ratio !== 1 ? [ratio, 0, 0, ratio, 0, 0] : undefined,
    }).promise;
  } catch {
    canvasRendered.delete(pageIndex);
  }
}

const destTargets = new Map<string, { page: number; top: number } | null>();

/** Page plus the XYZ top offset for an internal destination, resolved once. */
async function resolveDest(dest: string | unknown[]) {
  if (!pdf) return null;
  const key = JSON.stringify(dest);
  const cached = destTargets.get(key);
  if (cached !== undefined) return cached;
  let target: { page: number; top: number } | null = null;
  try {
    const index = await bookmarkPageIndex(pdf, dest);
    if (index !== null) {
      let top = 0;
      const explicit =
        typeof dest === "string" ? await pdf.getDestination(dest) : dest;
      const topValue = Array.isArray(explicit) ? explicit[3] : null;
      if (typeof topValue === "number") {
        const page = await pdf.getPage(index + 1);
        const wrapper = pagesEl.value?.querySelector<HTMLElement>(
          `.pdf-page[data-page="${index}"]`,
        );
        const scale = wrapper?.dataset.scale ? Number(wrapper.dataset.scale) : 1;
        const [, y] = page.getViewport({ scale }).convertToViewportPoint(0, topValue);
        if (Number.isFinite(y)) top = Math.max(0, y);
      }
      target = { page: index, top };
    }
  } catch {
    target = null;
  }
  destTargets.set(key, target);
  return target;
}

async function jumpToDest(dest: string | unknown[]) {
  const target = await resolveDest(dest);
  if (target) {
    scrollToPageNumber(target.page + 1, target.top);
  }
}

/** Transparent hit areas over PDF link annotations; text selection stays elsewhere. */
async function renderLinks(pageIndex: number, wrapper: HTMLElement) {
  const pdfDocument = pdf;
  if (!pdfDocument) return;
  const token = loadToken;
  try {
    const page = await pdfDocument.getPage(pageIndex + 1);
    const annotations: Array<{
      subtype?: string;
      rect?: number[];
      url?: string;
      dest?: string | unknown[] | null;
    }> = await page.getAnnotations({ intent: "display" });
    const scale = wrapper.dataset.scale ? Number(wrapper.dataset.scale) : 1;
    const viewport = page.getViewport({ scale });
    const layer = document.createElement("div");
    layer.className = "pdf-links";
    for (const annotation of annotations) {
      if (annotation.subtype !== "Link" || !Array.isArray(annotation.rect)) continue;
      const url =
        typeof annotation.url === "string" && /^https?:\/\//i.test(annotation.url)
          ? annotation.url
          : null;
      const dest = annotation.dest ?? null;
      if (!url && !dest) continue;
      const [x1, y1] = viewport.convertToViewportPoint(annotation.rect[0], annotation.rect[1]);
      const [x2, y2] = viewport.convertToViewportPoint(annotation.rect[2], annotation.rect[3]);
      const left = Math.min(x1, x2);
      const top = Math.min(y1, y2);
      const width = Math.abs(x2 - x1);
      const height = Math.abs(y2 - y1);
      if (width < 2 || height < 2) continue;
      const button = document.createElement("button");
      button.type = "button";
      button.className = "pdf-link";
      button.style.left = `${left}px`;
      button.style.top = `${top}px`;
      button.style.width = `${width}px`;
      button.style.height = `${height}px`;
      button.title = url ?? "跳转到引用位置";
      button.setAttribute("aria-label", button.title);
      if (url) {
        button.addEventListener("click", (event) => {
          event.preventDefault();
          emit("open-url", url);
        });
      } else if (dest) {
        button.addEventListener("click", () => void jumpToDest(dest));
      }
      layer.append(button);
    }
    if (token === loadToken && pdf === pdfDocument) {
      wrapper.append(layer);
    }
  } catch {
    // Damaged link annotations are optional; reading continues without them.
  }
}

async function renderTextLayer(pageIndex: number, wrapper: HTMLElement) {
  if (!pdf) {
    return;
  }
  const layer = wrapper.querySelector<HTMLElement>(".pdf-text");
  if (!layer || layer.childElementCount > 0 || layer.dataset.building) {
    return;
  }
  layer.dataset.building = "1";
  try {
    const page = await pdf.getPage(pageIndex + 1);
    const scale = wrapper.dataset.scale ? Number(wrapper.dataset.scale) : 1;
    const viewport = page.getViewport({ scale });
    await new TextLayer({
      textContentSource: await page.getTextContent(),
      container: layer,
      viewport,
    }).render();
    applyHighlights();
  } catch {
    // Text extraction can fail on damaged or scanned pages; the canvas stays readable.
  } finally {
    layer.dataset.building = "";
  }
}

function pageScale(width: number): number {
  const available = (scrollEl.value?.clientWidth ?? 800) - 32;
  return Math.min(5, Math.max(0.25, (available / width) * zoom.value));
}



/** First page starting at or below the viewport top, plus how far it began above. */
function scrollAnchor(): { index: number; offset: number } | null {
  const scroll = scrollEl.value;
  if (!scroll) return null;
  const top = scroll.getBoundingClientRect().top;
  const pages = [...scroll.querySelectorAll<HTMLElement>(".pdf-page")];
  let index = 0;
  for (const [i, page] of pages.entries()) {
    if (page.getBoundingClientRect().top >= top - 1) {
      index = i;
      break;
    }
    index = i;
  }
  const page = pages[index];
  if (!page) return null;
  return { index, offset: Math.max(0, top - page.getBoundingClientRect().top) };
}

async function rebuildForZoom(anchor: { index: number; offset: number } | null) {
  const token = ++loadToken;
  await buildPages(token);
  if (token !== loadToken) return;
  const scroll = scrollEl.value;
  const page = scroll?.querySelectorAll<HTMLElement>(".pdf-page")[anchor?.index ?? 0];
  if (scroll && page) {
    const relative = page.getBoundingClientRect().top - scroll.getBoundingClientRect().top + scroll.scrollTop;
    scroll.scrollTop = relative + (anchor?.offset ?? 0);
  }
  void ensureTextLayers();
}

function scheduleZoom(next: number) {
  const value = clampPdfZoom(next);
  if (value === zoom.value) return;
  const anchor = scrollAnchor();
  zoom.value = value;
  rememberZoom(value);
  window.clearTimeout(zoomTimer);
  zoomTimer = window.setTimeout(() => void rebuildForZoom(anchor), 120);
}

function onZoomWheel(event: WheelEvent) {
  scheduleZoom(zoom.value + (event.deltaY < 0 ? 0.1 : -0.1));
}

async function buildPages(token: number) {
  const container = pagesEl.value;
  if (!pdf || !container) {
    return;
  }
  container.replaceChildren();
  canvasRendered.clear();
  observer?.disconnect();
  observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) {
          continue;
        }
        const wrapper = entry.target as HTMLElement;
        const index = Number(wrapper.dataset.page);
        observer?.unobserve(wrapper);
        void renderCanvas(index, wrapper);
        void renderTextLayer(index, wrapper);
      }
    },
    { root: scrollEl.value, rootMargin: "600px 0px" },
  );
  for (let pageIndex = 0; pageIndex < pdf.numPages; pageIndex += 1) {
    if (token !== loadToken) {
      return;
    }
    const page = await pdf.getPage(pageIndex + 1);
    const unscaled = page.getViewport({ scale: 1 });
    const scale = pageScale(unscaled.width);
    const viewport = page.getViewport({ scale });
    const wrapper = document.createElement("div");
    wrapper.className = "pdf-page";
    wrapper.dataset.page = String(pageIndex);
    wrapper.dataset.scale = String(scale);
    wrapper.style.width = `${viewport.width}px`;
    wrapper.style.height = `${viewport.height}px`;
    wrapper.style.setProperty("--total-scale-factor", String(scale));
    wrapper.style.setProperty("--scale-round-x", "1px");
    wrapper.style.setProperty("--scale-round-y", "1px");
    const canvas = document.createElement("canvas");
    const textLayer = document.createElement("div");
    textLayer.className = "pdf-text";
    wrapper.append(canvas, textLayer);
    container.append(wrapper);
    observer.observe(wrapper);
    void renderLinks(pageIndex, wrapper);
    if (pageIndex === 0) {
      loading.value = false;
    }
  }
  loading.value = false;
}

async function load() {
  const token = ++loadToken;
  loading.value = true;
  error.value = null;
  loadingTask?.destroy();
  loadingTask = null;
  pdf = null;
  emit("bookmarks", []);
  currentPage = 1;
  try {
    loadingTask = getDocument({ data: base64ToBytes(props.data) });
    const document = await loadingTask.promise;
    if (token !== loadToken) {
      return;
    }
    pdf = document;
    await buildPages(token);
    currentPage = 1;
    emit("page", { page: 1, count: document.numPages });
    void ensureTextLayers();
    // A damaged bookmark tree must not prevent reading the pages.
    const outline = await document.getOutline().catch(() => null);
    if (pdf === document && outline) {
      const targets = flattenPdfBookmarks(outline);
      const resolved = await resolvePdfBookmarks(document, targets);
      if (pdf === document) emit("bookmarks", resolved);
    }
  } catch (cause) {
    if (token === loadToken) {
      error.value =
        cause instanceof Error ? cause.message : "无法解析这个 PDF 文件";
      loading.value = false;
    }
  }
}

function applyHighlights() {
  const container = pagesEl.value;
  if (!container) {
    return;
  }
  applyRegionMarks(container, props.regions ?? [], selectedRegion.value);
}

function setSelectedRegion(id: string | null) {
  selectedRegion.value = id;
  if (pagesEl.value) {
    setSelectedRegionMark(pagesEl.value, id);
  }
}

let selectionFrame = 0;

function updateSelection() {
  selectionFrame = 0;
  const container = pagesEl.value;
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
  if (!range.toString().trim()) {
    emit("selection", null);
    return;
  }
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

// Anchors store page-independent text quotes; resolution needs every text layer,
// so pages outside the lazy-canvas window still get their text layer built.
async function ensureTextLayers() {
  const token = loadToken;
  if (!pdf || !pagesEl.value) {
    return;
  }
  const wrappers = [
    ...pagesEl.value.querySelectorAll<HTMLElement>(".pdf-page"),
  ];
  for (const wrapper of wrappers) {
    if (token !== loadToken) {
      return;
    }
    if (wrapper.querySelector(".pdf-text")?.childElementCount === 0) {
      await renderTextLayer(Number(wrapper.dataset.page), wrapper);
    }
  }
  if (token === loadToken) {
    window.dispatchEvent(new Event("pdf-text-ready"));
  }
}

/** Wait for every page's text layer, then return the page text in reading order. */
async function documentText(): Promise<string> {
  await ensureTextLayers();
  return pagesEl.value?.innerText ?? "";
}

let currentPage = 1;
let pageFrame = 0;
const quoteTimers = new Set<number>();

function flashQuoteTarget(element: Element) {
  element.classList.add("is-quote-target");
  const timer = window.setTimeout(() => {
    quoteTimers.delete(timer);
    element.classList.remove("is-quote-target");
  }, 1600);
  quoteTimers.add(timer);
}

function emitCurrentPage() {
  if (!pdf || !scrollEl.value) return;
  const top = scrollEl.value.getBoundingClientRect().top;
  let page = 1;
  for (const wrapper of scrollEl.value.querySelectorAll<HTMLElement>(".pdf-page")) {
    if (wrapper.getBoundingClientRect().top - top > 60) break;
    page = Number(wrapper.dataset.page) + 1;
  }
  if (page === currentPage) return;
  currentPage = page;
  emit("page", { page, count: pdf.numPages });
}

function onPagesScroll() {
  if (pageFrame) return;
  pageFrame = window.requestAnimationFrame(() => {
    pageFrame = 0;
    emitCurrentPage();
  });
}

function scrollToPageOf(quote: TheoryQuoteAnchor): boolean {
  const container = pagesEl.value;
  if (!container) {
    return false;
  }
  const resolved = resolveQuote(container, quote);
  const wrapper = resolved?.range.startContainer.parentElement?.closest(".pdf-page");
  if (!wrapper) {
    return false;
  }
  wrapper.scrollIntoView({ block: "center", inline: "nearest" });
  flashQuoteTarget(wrapper);
  return true;
}

async function scrollToQuote(quote: TheoryQuoteAnchor): Promise<boolean> {
  const capturedToken = loadToken;
  const capturedPdf = pdf;
  await ensureTextLayers();
  if (capturedToken !== loadToken || capturedPdf !== pdf) {
    return false;
  }
  return scrollToPageOf(quote);
}

function quoteResolves(quote: TheoryQuoteAnchor): boolean {
  const container = pagesEl.value;
  return Boolean(container && resolveQuote(container, quote));
}

function scrollToPageNumber(pageNumber: number, topOffset = 0): boolean {
  const page = pagesEl.value?.querySelector<HTMLElement>(`.pdf-page[data-page="${pageNumber - 1}"]`);
  const container = scrollEl.value;
  if (!page || !container) return false;
  // Align inside this scroller directly: scrollIntoView also moves ancestors
  // and WebKitGTK left the page short of the top by the header height.
  const pageTop =
    container.scrollTop + page.getBoundingClientRect().top - container.getBoundingClientRect().top;
  const max = Math.max(0, container.scrollHeight - container.clientHeight);
  container.scrollTo({ top: Math.min(max, Math.max(0, pageTop + topOffset)) });
  flashQuoteTarget(page);
  return true;
}

function scrollToBookmark(bookmark: PdfBookmark): boolean {
  if (!pdf || bookmark.page === null) return false;
  return scrollToPageNumber(bookmark.page);
}

function scrollToAnchor(_anchor: string): boolean {
  return false;
}

function onResize() {
  void buildPages(++loadToken).then(() => void ensureTextLayers());
}

let resizeTimer = 0;
function scheduleResize() {
  window.clearTimeout(resizeTimer);
  resizeTimer = window.setTimeout(onResize, 250);
}

onMounted(() => {
  document.addEventListener("selectionchange", scheduleSelection);
  window.addEventListener("resize", scheduleResize);
  void load();
});

watch(
  () => props.data,
  () => void load(),
);

watch(
  () => props.regions,
  () => void nextTick(() => {
    applyHighlights();
    void ensureTextLayers();
  }),
  { deep: true },
);

onBeforeUnmount(() => {
  loadToken += 1;
  document.removeEventListener("selectionchange", scheduleSelection);
  window.removeEventListener("resize", scheduleResize);
  window.clearTimeout(resizeTimer);
  if (selectionFrame) {
    window.cancelAnimationFrame(selectionFrame);
  }
  if (pageFrame) {
    window.cancelAnimationFrame(pageFrame);
    pageFrame = 0;
  }
  window.clearTimeout(zoomTimer);
  for (const timer of quoteTimers) {
    window.clearTimeout(timer);
  }
  quoteTimers.clear();
  observer?.disconnect();
  observer = null;
  if (pagesEl.value) {
    clearRegionMarks(pagesEl.value);
  }
  loadingTask?.destroy();
  loadingTask = null;
  pdf = null;
});

defineExpose({ scrollToQuote, quoteResolves, scrollToAnchor, scrollToBookmark, setSelectedRegion, documentText });
</script>

<template>
  <div class="pdf-shell">
    <div
      ref="scrollEl"
      class="pdf-reader"
      role="document"
      :aria-label="name"
      @scroll.passive="onPagesScroll"
      @mouseup="scheduleSelection"
      @keyup="scheduleSelection"
      @wheel.ctrl.prevent="onZoomWheel"
    >
      <p v-if="loading" class="pdf-status">正在解析 {{ name }} …</p>
      <p v-else-if="error" class="pdf-status is-error" role="alert">
        {{ error }}
      </p>
      <div ref="pagesEl" class="pdf-pages" />
    </div>
    <div class="pdf-zoom" role="group" aria-label="缩放">
      <button type="button" aria-label="缩小" title="缩小（Ctrl+滚轮）" :disabled="zoom <= 0.5" @click="scheduleZoom(zoom - 0.1)">
        -
      </button>
      <button type="button" class="pdf-zoom-value" title="恢复 100%" @click="scheduleZoom(1)">
        {{ Math.round(zoom * 100) }}%
      </button>
      <button type="button" aria-label="放大" title="放大（Ctrl+滚轮）" :disabled="zoom >= 3" @click="scheduleZoom(zoom + 0.1)">
        +
      </button>
    </div>
  </div>
</template>

<style scoped>
.pdf-shell {
  position: relative;
  height: 100%;
}

.pdf-reader {
  height: 100%;
  overflow: auto;
  background: var(--shell);
}

.pdf-zoom {
  position: absolute;
  right: 12px;
  bottom: 12px;
  z-index: 3;
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 3px;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: var(--canvas);
  box-shadow: 0 4px 14px rgb(20 32 38 / 16%);
}

.pdf-zoom button {
  min-width: 24px;
  height: 22px;
  padding: 0 5px;
  border: none;
  border-radius: 4px;
  background: none;
  color: var(--muted);
  cursor: pointer;
  font-size: 12px;
}

.pdf-zoom button:hover:not(:disabled),
.pdf-zoom button:focus-visible {
  background: var(--accent-soft);
  color: var(--accent);
}

.pdf-zoom button:disabled {
  cursor: default;
  opacity: 0.4;
}

.pdf-zoom-value {
  min-width: 42px !important;
  color: var(--body) !important;
  font-variant-numeric: tabular-nums;
}

.pdf-status {
  margin: 16px;
  color: var(--muted);
  font-size: 13px;
}

.pdf-status.is-error {
  color: var(--danger);
}

.pdf-pages {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 14px;
  padding: 16px;
}
</style>

<style>
/* The page wrapper and its text layer are built imperatively, so these rules cannot be scoped. */
.pdf-page {
  position: relative;
  flex: none;
  background: #fff;
  box-shadow: 0 1px 3px rgb(0 0 0 / 14%);
}

.pdf-links {
  position: absolute;
  inset: 0;
  z-index: 2;
  pointer-events: none;
}

.pdf-link {
  position: absolute;
  padding: 0;
  border: 0;
  border-radius: 2px;
  background: transparent;
  cursor: pointer;
  pointer-events: auto;
}

.pdf-link:hover,
.pdf-link:focus-visible {
  background: rgb(47 111 237 / 12%);
  outline: 1px solid rgb(47 111 237 / 35%);
}

.pdf-page.is-quote-target {
  outline: 2px solid var(--accent-line);
}

.pdf-page canvas {
  display: block;
}
.pdf-text {
  position: absolute;
  inset: 0;
  overflow: clip;
  opacity: 1;
  line-height: 1;
  text-align: initial;
  letter-spacing: normal;
  word-spacing: normal;
  text-size-adjust: none;
  forced-color-adjust: none;
  transform-origin: 0 0;
  caret-color: CanvasText;
  z-index: 0;
  --min-font-size: 1;
  --text-scale-factor: calc(var(--total-scale-factor) * var(--min-font-size));
  --min-font-size-inv: calc(1 / var(--min-font-size));
}

.pdf-text :is(span, br):not(.theory-region-mark) {
  color: transparent;
  position: absolute;
  white-space: pre;
  cursor: text;
  transform-origin: 0% 0%;
  user-select: text;
}

.pdf-text > :not(.markedContent),
.pdf-text .markedContent span:not(.markedContent) {
  z-index: 1;
  --font-height: 0;
  font-size: calc(var(--text-scale-factor) * var(--font-height));
  --scale-x: 1;
  --rotate: 0deg;
  transform: rotate(var(--rotate)) scaleX(var(--scale-x))
    scale(var(--min-font-size-inv));
}

.pdf-text .markedContent {
  display: contents;
}

.pdf-text span[role="img"] {
  user-select: none;
  cursor: default;
}

.pdf-text ::selection {
  background: rgb(0 100 255 / 28%);
}
</style>
