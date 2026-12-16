<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  getDocument,
  GlobalWorkerOptions,
  TextLayer,
  type PDFDocumentLoadingTask,
  type PDFDocumentProxy,
  type RenderTask,
} from "pdfjs-dist";
import workerSrc from "pdfjs-dist/build/pdf.worker.min.mjs?url";
import rendererWorkerSrc from "pdfjs-dist/build/pdf.renderer.min.mjs?url";
import { bookmarkPageIndex, flattenPdfBookmarks, resolvePdfBookmarks, type PdfBookmark } from "../lib/pdfBookmarks";
import { clampPdfZoom, rememberedZoom, rememberZoom } from "../lib/pdfZoom";
import { readPdfPosition, rememberPdfPosition } from "../lib/theorySession";
import { installFastPdfTextMeasurement } from "../lib/pdfTextMeasure";
import type { PageArea, TheoryQuoteAnchor } from "../lib/types";
import {
  applyRegionMarks,
  clearRegionMarks,
  setSelectedRegionMark,
  type RegionHighlight,
} from "../lib/theoryMarks";
import {
  captureQuote,
  captureRegionAnchors,
  resolveQuoteUnique,
  resolveQuote,
  type TheorySelection,
} from "../lib/theoryAnchors";

GlobalWorkerOptions.workerSrc = workerSrc;
// PDF.js 6 can paint page canvases in a dedicated renderer worker. Without
// rendererSrc every complex equations page is drawn on the main thread and
// blocks reading/scrolling for a second or more.
GlobalWorkerOptions.rendererSrc = rendererWorkerSrc;
installFastPdfTextMeasurement();

const props = defineProps<{
  data: string;
  name: string;
  sessionKey?: string;
  zoomTarget?: HTMLElement;
  regions?: RegionHighlight[];
}>();

const emit = defineEmits<{
  selection: [value: TheorySelection | null];
  bookmarks: [value: PdfBookmark[]];
  surfaces: [pages: HTMLElement[]];
  page: [value: { page: number; count: number }];
  "open-url": [url: string];
}>();

const scrollEl = ref<HTMLElement | null>(null);
const documentDigest = ref("");
const pagesEl = ref<HTMLElement | null>(null);
const error = ref<string | null>(null);
const loading = ref(true);
const textReady = ref(false);
const selectedRegion = ref<string | null>(null);
const zoom = ref(rememberedZoom());
let zoomTimer = 0;

let pdf: PDFDocumentProxy | null = null;
let loadingTask: PDFDocumentLoadingTask | null = null;
let observer: IntersectionObserver | null = null;
let linkVisibility: IntersectionObserver | null = null;
let loadToken = 0;
let initialLayout = false;
let resizeAfterOpen = false;
// Keep the searchable text, but rasterize only pages near the viewport.
const pageRenders = new Map<HTMLElement, { task?: RenderTask }>();
const pageSizes = new WeakMap<HTMLElement, { width: number; height: number }>();
const maxCanvasPixels = 8 * 1024 * 1024;

// Keep the 600 px prefetch band, but never make the page under the cursor
// wait for two offscreen replacements. Their last complete image stays put.
// A scroll can reveal a prefetched page without crossing the observer's
// outer boundary, so promote it on the next scroll frame as well.
const nearbyRasters = new Set<HTMLElement>();
let nearbyTimer = 0;
// Detailed PDF.js text spans are kept for nearby pages only. Far pages keep a
// single hidden text node so quotes/search still see the exact page text
// without thousands of spans participating in WebView style/layout work.
const detailedTextLayers = new WeakMap<HTMLElement, HTMLElement>();
const textBuildTasks = new WeakMap<HTMLElement, Promise<void>>();
let textExpandTimer = 0;
let lastReaderScrollAt = 0;
function canCollapseTextLayers() {
  return !(props.regions?.length);
}
function isNearPage(wrapper: HTMLElement) {
  const scroll = scrollEl.value;
  if (!scroll) return true;
  const page = wrapper.getBoundingClientRect();
  const view = scroll.getBoundingClientRect();
  return page.bottom >= view.top - 600 && page.top <= view.bottom + 600;
}
function collapseTextLayer(wrapper: HTMLElement) {
  if (!canCollapseTextLayers()) return;
  const detail = detailedTextLayers.get(wrapper);
  const current = wrapper.querySelector<HTMLElement>(".pdf-text");
  if (!detail || !current || current !== detail) return;
  const scale = Number(wrapper.dataset.scale) || 1;
  const placeholder = document.createElement("div");
  placeholder.className = "pdf-text is-collapsed";
  placeholder.dataset.rendered = "1";
  placeholder.style.transform = `scale(${scale})`;
  const text = document.createElement("span");
  text.textContent = detail.textContent ?? "";
  placeholder.append(text);
  wrapper.replaceChild(placeholder, detail);
}
function expandTextLayer(wrapper: HTMLElement) {
  const detail = detailedTextLayers.get(wrapper);
  if (!detail) return;
  const current = wrapper.querySelector<HTMLElement>(".pdf-text");
  if (current === detail) return;
  if (current) current.remove();
  const scale = Number(wrapper.dataset.scale) || 1;
  detail.style.transform = `scale(${scale})`;
  wrapper.append(detail);
}
function expandNearTextLayers() {
  const container = pagesEl.value;
  if (!container || !canCollapseTextLayers()) return;
  for (const wrapper of Array.from(container.children) as HTMLElement[]) {
    if (isNearPage(wrapper)) expandTextLayer(wrapper);
  }
}

function clearNearby() {
  window.clearTimeout(nearbyTimer);
  nearbyRasters.clear();
}

function refreshNearby(view?: DOMRect) {
  for (const wrapper of nearbyRasters) {
    if (view && view.height > 0) {
      const box = wrapper.getBoundingClientRect();
      if (box.bottom <= view.top || box.top >= view.bottom) continue;
    }
    nearbyRasters.delete(wrapper);
    void renderCanvas(Number(wrapper.dataset.page), wrapper, true);
  }
}

function releasePage(wrapper: HTMLElement) {
  nearbyRasters.delete(wrapper);
  const render = pageRenders.get(wrapper);
  if (!render) return;
  pageRenders.delete(wrapper);
  render.task?.cancel();
  const canvas = wrapper.querySelector("canvas");
  if (canvas) {
    delete canvas.dataset.paperReady;
    canvas.width = canvas.height = 0;
  }
}

function releaseRasters() {
  clearNearby();
  observer?.disconnect();
  linkVisibility?.disconnect();
  linkVisibility = null;
  for (const wrapper of pageRenders.keys()) releasePage(wrapper);
}

function base64ToBytes(value: string): Uint8Array {
  const binary = atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

async function renderCanvas(pageIndex: number, wrapper: HTMLElement, refresh = false) {
  const current = wrapper.querySelector("canvas");
  const prior = pageRenders.get(wrapper);
  if (!pdf || !current || (prior && !refresh)) return;
  prior?.task?.cancel();
  const render: { task?: RenderTask } = {};
  pageRenders.set(wrapper, render);
  // Keep a finished raster under the text while the replacement renders.
  // Never reuse a canvas that PDF.js could still be releasing after cancel.
  const canvas = prior ? document.createElement("canvas") : current;
  try {
    const page = await pdf.getPage(pageIndex + 1);
    if (pageRenders.get(wrapper) !== render) return;
    const viewport = page.getViewport({ scale: Number(wrapper.dataset.scale) || 1 });
    // Supersample fine equations on 1x screens. CSS and selectable text
    // stay in page coordinates, including at fractional Windows scaling.
    const ratio = Math.min(
      Math.max(2, window.devicePixelRatio || 1),
      Math.sqrt(maxCanvasPixels / (viewport.width * viewport.height)),
      16384 / Math.max(viewport.width, viewport.height),
    );
    const width = Math.max(1, Math.floor(viewport.width * ratio));
    const height = Math.max(1, Math.floor(viewport.height * ratio));
    if (current.dataset.paperReady && current.width === width && current.height === height) return;
    canvas.width = width;
    canvas.height = height;
    render.task = page.render({
      canvas,
      viewport,
      transform: [canvas.width / viewport.width, 0, 0, canvas.height / viewport.height, 0, 0],
    });
    await render.task.promise;
    render.task = undefined;
    if (pageRenders.get(wrapper) !== render) return;
    canvas.dataset.paperReady = "true";
    if (canvas !== current) {
      current.replaceWith(canvas);
      current.width = current.height = 0;
    }
  } catch {
    if (pageRenders.get(wrapper) !== render) return;
    render.task = undefined;
    // A failed refresh must not blank the last readable image.
    if (!current.dataset.paperReady) releasePage(wrapper);
  } finally {
    if (canvas !== current && canvas.parentNode !== wrapper) canvas.width = canvas.height = 0;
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
        // Cache page units. Choose the live scale only when jumping.
        const [, y] = page.getViewport({ scale: 1 }).convertToViewportPoint(0, topValue);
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
    const page = pagesEl.value?.children[target.page] as HTMLElement | undefined;
    scrollToPageNumber(target.page + 1, target.top * (Number(page?.dataset.scale) || 1));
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
      button.tabIndex = -1;
      button.style.left = `${100 * left / viewport.width}%`;
      button.style.top = `${100 * top / viewport.height}%`;
      button.style.width = `${100 * width / viewport.width}%`;
      button.style.height = `${100 * height / viewport.height}%`;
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
    if (token === loadToken && pdf === pdfDocument && wrapper.parentElement === pagesEl.value) {
      wrapper.append(layer);
      for (const link of layer.children) linkVisibility?.observe(link);
    }
  } catch {
    // Damaged link annotations are optional; reading continues without them.
  }
}

async function renderTextLayer(pageIndex: number, wrapper: HTMLElement) {
  const existing = textBuildTasks.get(wrapper);
  if (existing) {
    return existing;
  }
  const task = (async () => {
    if (!pdf) return;
    const layer = wrapper.querySelector<HTMLElement>(".pdf-text");
    if (!layer || detailedTextLayers.has(wrapper) || layer.dataset.building || layer.dataset.rendered) {
      return;
    }
    layer.dataset.building = "1";
    try {
      const page = await pdf.getPage(pageIndex + 1);
      // PDF text has fixed positions. Build it once in page units. Changing
      // inherited font metrics for every word on every zoom reflows the book.
      const viewport = page.getViewport({ scale: 1 });
      // TextLayer sets styles and builds spans without needing layout, so a
      // detached container can hold the detailed layer until the page is near.
      const detail = document.createElement("div");
      detail.className = "pdf-text";
      detail.style.setProperty("--total-scale-factor", String(page.userUnit || 1));
      await new TextLayer({
        textContentSource: await page.getTextContent(),
        container: detail,
        viewport,
      }).render();
      // An image-only page is still a completed text layer.
      detail.dataset.rendered = "1";
      const scale = Number(wrapper.dataset.scale) || 1;
      detail.style.transform = `scale(${scale})`;
      detailedTextLayers.set(wrapper, detail);
      const placeholder = document.createElement("div");
      placeholder.className = "pdf-text is-collapsed";
      placeholder.dataset.rendered = "1";
      placeholder.style.transform = `scale(${scale})`;
      const text = document.createElement("span");
      text.textContent = detail.textContent ?? "";
      placeholder.append(text);
      layer.replaceWith(placeholder);
      if (!canCollapseTextLayers() || isNearPage(wrapper)) {
        expandTextLayer(wrapper);
      }
      applyHighlights();
    } catch {
      // Text extraction can fail on damaged or scanned pages; the canvas stays readable.
    } finally {
      layer.dataset.building = "";
    }
  })();
  textBuildTasks.set(wrapper, task);
  try {
    await task;
  } finally {
    textBuildTasks.delete(wrapper);
  }
}

function sizePage(wrapper: HTMLElement, size: { width: number; height: number }) {
  const scale = Math.min(5, Math.max(0.25, (lastWidth - 16) / size.width * zoom.value));
  if (Number(wrapper.dataset.scale) === scale) return;
  wrapper.dataset.scale = String(scale);
  wrapper.style.width = `${size.width * scale}px`;
  wrapper.style.height = `${size.height * scale}px`;
  const text = wrapper.querySelector<HTMLElement>(".pdf-text");
  if (text) text.style.transform = `scale(${scale})`;
}

interface ReadingAnchor {
  index: number;
  offset: number;
  focus?: { x: number; y: number; fraction: number };
}

/** Remember the top of the viewport. An explicit zoom can follow the cursor instead. */
function scrollAnchor(zoomAt?: WheelEvent | "center"): ReadingAnchor | null {
  const scroll = scrollEl.value;
  if (!scroll) return null;
  const view = scroll.getBoundingClientRect();
  const cursor = zoomAt === "center" ? undefined : zoomAt;
  const top = cursor?.clientY ?? view.top;
  const pages = [...scroll.querySelectorAll<HTMLElement>(".pdf-page")];
  let index = 0;
  for (const [i, page] of pages.entries()) {
    if (page.getBoundingClientRect().bottom > top + 1) {
      index = i;
      break;
    }
    index = i;
  }
  const page = pages[index];
  if (!page) return null;
  const rect = page.getBoundingClientRect();
  const anchor: ReadingAnchor = { index, offset: (top - rect.top) / Math.max(1, rect.height) };
  if (zoomAt && rect.width > 0) {
    const left = cursor?.clientX ?? view.left + scroll.clientWidth / 2;
    anchor.focus = { x: left - view.left, y: top - view.top, fraction: (left - rect.left) / rect.width };
  }
  return anchor;
}

function restorePosition(anchor: ReadingAnchor | null) {
  const scroll = scrollEl.value;
  const page = pagesEl.value?.children[anchor?.index ?? 0];
  if (scroll && page) {
    const rect = page.getBoundingClientRect();
    const view = scroll.getBoundingClientRect();
    const focus = anchor?.focus;
    if (focus) scroll.scrollLeft += rect.left - view.left + focus.fraction * rect.width - focus.x;
    scroll.scrollTop += rect.top - view.top + (anchor?.offset ?? 0) * rect.height - (focus?.y ?? 0);
    rememberPageBounds();
    emitCurrentPage();
  }
}

let rememberTimer = 0;
function rememberPosition() {
  if (!props.sessionKey || !textReady.value) return;
  const anchor = scrollAnchor();
  if (!anchor) return;
  rememberPdfPosition(props.sessionKey, { ...anchor, page: currentPage });
}

function resumePosition() {
  if (!props.sessionKey) return;
  const anchor = readPdfPosition(props.sessionKey);
  if (anchor) restorePosition(anchor);
}

function resizePages(anchor: ReadingAnchor | null) {
  const container = pagesEl.value;
  const width = scrollEl.value?.clientWidth;
  if (!pdf || !container || !width) return;
  if (initialLayout) {
    resizeAfterOpen = true;
    return;
  }
  lastWidth = width;
  lastRatio = window.devicePixelRatio;
  // Geometry changes leave the text, links, selection and observers intact.
  // Batch all style writes before reading layout to restore the scroll anchor.
  const pages = Array.from(container.children) as HTMLElement[];
  for (const wrapper of pages) {
    const size = pageSizes.get(wrapper);
    if (size) sizePage(wrapper, size);
  }
  rememberPageBounds();
  restorePosition(anchor);
  emit("surfaces", pages);
  clearNearby();
  for (const [wrapper, render] of pageRenders) {
    // A first render must never be delayed. Supersede pending work now.
    if (render.task || !wrapper.querySelector("canvas[data-paper-ready]")) {
      void renderCanvas(Number(wrapper.dataset.page), wrapper, true);
    } else {
      nearbyRasters.add(wrapper);
    }
  }
  refreshNearby(scrollEl.value?.getBoundingClientRect());
  if (nearbyRasters.size) nearbyTimer = window.setTimeout(refreshNearby, 160);
}

function scheduleZoom(next: number, cursor?: WheelEvent) {
  const value = clampPdfZoom(next);
  if (value === zoom.value) return;
  const anchor = scrollAnchor(cursor ?? "center");
  zoom.value = value;
  rememberZoom(value);
  window.clearTimeout(zoomTimer);
  zoomTimer = window.setTimeout(() => resizePages(anchor), 60);
}

function onZoomWheel(event: WheelEvent) {
  if (event.deltaY) scheduleZoom(zoom.value + (event.deltaY < 0 ? 0.1 : -0.1), event);
}

async function buildPages(token: number) {
  textReady.value = false;
  const container = pagesEl.value;
  if (!pdf || !container) {
    return;
  }
  lastWidth = scrollEl.value?.clientWidth ?? 0;
  lastRatio = window.devicePixelRatio;
  releaseRasters();
  destTargets.clear();
  emit("surfaces", []);
  container.replaceChildren();
  pageBounds = [];
  observer = new IntersectionObserver(
    (entries) => {
      if (token !== loadToken) return;
      for (const entry of entries) {
        const wrapper = entry.target as HTMLElement;
        if (!entry.isIntersecting) {
          releasePage(wrapper);
          collapseTextLayer(wrapper);
          continue;
        }
        const index = Number(wrapper.dataset.page);
        void renderCanvas(index, wrapper);
        // Attaching dense glyph spans while the wheel is moving costs a
        // layout pass on the next page. Keep the light placeholder during the
        // gesture and expand near pages once scrolling has settled.
        if (detailedTextLayers.has(wrapper)) {
          if (performance.now() - lastReaderScrollAt > 140) expandTextLayer(wrapper);
        }
        else void renderTextLayer(index, wrapper);
      }
    },
    { root: scrollEl.value, rootMargin: "600px 0px" },
  );
  // Pages are rendered ahead of the viewport. Tabbing back from a margin
  // marker must not scroll to the final citation in a distant chapter.
  linkVisibility = new IntersectionObserver(entries => {
    if (token !== loadToken) return;
    for (const entry of entries) {
      const link = entry.target as HTMLButtonElement;
      link.tabIndex = entry.isIntersecting && entry.intersectionRatio >= .5 ? 0 : -1;
    }
  }, { root: scrollEl.value, threshold: .5 });
  for (let pageIndex = 0; pageIndex < pdf.numPages; pageIndex += 1) {
    if (token !== loadToken) {
      return;
    }
    const page = await pdf.getPage(pageIndex + 1);
    if (token !== loadToken || container !== pagesEl.value) return;
    const unscaled = page.getViewport({ scale: 1 });
    const wrapper = document.createElement("div");
    wrapper.className = "pdf-page";
    wrapper.dataset.page = String(pageIndex);
    const size = { width: unscaled.width, height: unscaled.height };
    pageSizes.set(wrapper, size);
    wrapper.style.setProperty("--scale-round-x", "0.01px");
    wrapper.style.setProperty("--scale-round-y", "0.01px");
    const canvas = document.createElement("canvas");
    const textLayer = document.createElement("div");
    textLayer.className = "pdf-text";
    wrapper.append(canvas, textLayer);
    sizePage(wrapper, size);
    container.append(wrapper);
    observer.observe(wrapper);
    void renderLinks(pageIndex, wrapper);
    if (pageIndex === 0) {
      loading.value = false;
    }
  }
  emit("surfaces", Array.from(container.children) as HTMLElement[]);
  rememberPageBounds();
  loading.value = false;
}

async function load() {
  const token = ++loadToken;
  clearNearby();
  window.clearTimeout(zoomTimer);
  initialLayout = false;
  resizeAfterOpen = false;
  textReady.value = false;
  loading.value = true;
  error.value = null;
  loadingTask?.destroy();
  loadingTask = null;
  pdf = null;
  emit("bookmarks", []);
  currentPage = 1;
  emittedPage = 1;
  window.clearTimeout(pageEmitTimer);
  pageEmitTimer = 0;
  window.clearTimeout(textExpandTimer);
  lastReaderScrollAt = 0;
  try {
    documentDigest.value = "";
    const data = base64ToBytes(props.data);
    // Hash before PDF.js transfers the buffer to its worker. Never reuse page
    // coordinates on a different revision that happens to have the same path.
    const hash = await crypto.subtle.digest("SHA-256", data as Uint8Array<ArrayBuffer>);
    if (token !== loadToken) return;
    documentDigest.value = Array.from(new Uint8Array(hash), byte => byte.toString(16).padStart(2, "0")).join("");
    loadingTask = getDocument({ data });
    const document = await loadingTask.promise;
    if (token !== loadToken) {
      return;
    }
    pdf = document;
    initialLayout = true;
    await buildPages(token);
    if (token !== loadToken) return;
    initialLayout = false;
    currentPage = 1;
    emit("page", { page: 1, count: document.numPages });
    resumePosition();
    if (resizeAfterOpen || lastWidth !== scrollEl.value?.clientWidth || lastRatio !== window.devicePixelRatio) {
      resizeAfterOpen = false;
      resizePages(scrollAnchor());
    }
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
      initialLayout = false;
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
    if (!detailedTextLayers.has(wrapper) && wrapper.querySelector<HTMLElement>(".pdf-text")?.dataset.rendered !== "1") {
      await renderTextLayer(Number(wrapper.dataset.page), wrapper);
    }
  }
  if (token === loadToken && wrappers.length === pdf.numPages) {
    if (canCollapseTextLayers()) {
      for (const wrapper of wrappers) {
        if (!isNearPage(wrapper)) collapseTextLayer(wrapper);
      }
    }
    textReady.value = true;
    window.dispatchEvent(new Event("pdf-text-ready"));
  }
}

watch(() => props.regions, regions => {
  if (!regions?.length) return;
  for (const wrapper of Array.from(pagesEl.value?.querySelectorAll<HTMLElement>(".pdf-page") ?? [])) {
    expandTextLayer(wrapper);
  }
  applyHighlights();
});

/** Wait for every page's text layer, then return the page text in reading order. */
async function documentText(): Promise<string> {
  await ensureTextLayers();
  // Collapsed pages keep a single exact text node and opacity 0; innerText
  // omits that rendered-hidden text, so read each page layer directly.
  const layers = pagesEl.value?.querySelectorAll<HTMLElement>(".pdf-page .pdf-text") ?? [];
  return Array.from(layers, layer => layer.textContent ?? "").join("\n");
}

let currentPage = 1;
let emittedPage = 1;
let pageEmitTimer = 0;
let pageFrame = 0;
let pageBounds: { top: number; bottom: number }[] = [];
const quoteTimers = new Set<number>();

function rememberPageBounds() {
  const scroll = scrollEl.value;
  const container = pagesEl.value;
  if (!scroll || !container) {
    pageBounds = [];
    return;
  }
  const view = scroll.getBoundingClientRect();
  const base = scroll.scrollTop - view.top;
  pageBounds = Array.from(container.children, (wrapper) => {
    const rect = wrapper.getBoundingClientRect();
    return { top: rect.top + base, bottom: rect.bottom + base };
  });
}

function flashQuoteTarget(element: Element) {
  element.classList.add("is-quote-target");
  const timer = window.setTimeout(() => {
    quoteTimers.delete(timer);
    element.classList.remove("is-quote-target");
  }, 1600);
  quoteTimers.add(timer);
}

function flushPageEmit() {
  window.clearTimeout(pageEmitTimer);
  pageEmitTimer = 0;
  if (!pdf || currentPage === emittedPage) return;
  emittedPage = currentPage;
  emit("page", { page: currentPage, count: pdf.numPages });
}

function emitCurrentPage(defer = false) {
  if (!pdf || !scrollEl.value) return;
  if (pageBounds.length !== pdf.numPages) rememberPageBounds();
  const viewTop = scrollEl.value.scrollTop;
  const viewHeight = scrollEl.value.clientHeight || scrollEl.value.getBoundingClientRect().height;
  const viewBottom = viewTop + viewHeight;
  let page = currentPage, visible = 0;
  for (const [index, rect] of pageBounds.entries()) {
    if (rect.top >= viewBottom) break;
    const height = Math.min(rect.bottom, viewBottom) - Math.max(rect.top, viewTop);
    if (height > visible + 0.5) {
      visible = height;
      page = index + 1;
    }
  }
  if (page === currentPage) return;
  currentPage = page;
  if (defer) {
    window.clearTimeout(pageEmitTimer);
    pageEmitTimer = window.setTimeout(flushPageEmit, 140);
  } else {
    flushPageEmit();
  }
}

function onPagesScroll() {
  lastReaderScrollAt = performance.now();
  window.clearTimeout(textExpandTimer);
  textExpandTimer = window.setTimeout(expandNearTextLayers, 140);
  window.clearTimeout(rememberTimer);
  rememberTimer = window.setTimeout(rememberPosition, 220);
  if (pageFrame) return;
  pageFrame = window.requestAnimationFrame(() => {
    pageFrame = 0;
    if (nearbyRasters.size) refreshNearby(scrollEl.value?.getBoundingClientRect());
    emitCurrentPage(true);
  });
}

function scrollToPageOf(quote: TheoryQuoteAnchor): boolean {
  const container = pagesEl.value;
  if (!container) {
    return false;
  }
  const resolved = resolveQuote(container, quote);
  const wrapper = resolved?.range.startContainer.parentElement?.closest(".pdf-page");
  const scroll = scrollEl.value;
  if (!resolved || !wrapper || !scroll) {
    return false;
  }
  const page = wrapper.getBoundingClientRect();
  const target = resolved.range.getBoundingClientRect();
  const viewport = scroll.getBoundingClientRect();
  // Show the whole page if it fits. At large zoom keep the actual quote visible.
  const offset = page.height <= viewport.height
    ? (page.height - viewport.height) / 2
    : Math.max(0, Math.min(page.height - viewport.height, target.top - page.top - viewport.height / 3));
  scroll.scrollTop += page.top - viewport.top + offset;
  emitCurrentPage();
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

function uniqueQuote(quote: TheoryQuoteAnchor) {
  const container = pagesEl.value;
  const match = container && resolveQuoteUnique(container,quote);
  return match ? captureQuote(container!,match.range) : null;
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
  emitCurrentPage();
  return true;
}

function scrollToBookmark(bookmark: PdfBookmark): boolean {
  if (!pdf || bookmark.page === null) return false;
  return scrollToPageNumber(bookmark.page);
}

function scrollToAnchor(_anchor: string): boolean {
  return false;
}

let lastWidth = 0;
let lastRatio = 0;
let readerObserver: ResizeObserver | undefined;
function onResize() {
  const width = scrollEl.value?.clientWidth;
  if (!width || !pdf || loading.value) return;
  if (lastWidth === width && lastRatio === window.devicePixelRatio) return;
  resizePages(scrollAnchor());
}

// The reader's border box is set by its pane and reserves the scrollbar.
// Fit it before the next connector measurement. Only a native window resize
// needs a trailing delay while the user is still dragging the outer window.
let panePending = false;
let resizeTimer = 0;
function schedulePaneResize() {
  if (resizeTimer || panePending) return;
  panePending = true;
  void nextTick(() => {
    panePending = false;
    if (!resizeTimer) onResize();
  });
}
function scheduleResize() {
  window.clearTimeout(resizeTimer);
  resizeTimer = window.setTimeout(() => {
    resizeTimer = 0;
    onResize();
  }, 100);
}

onMounted(() => {
  window.addEventListener("beforeunload", rememberPosition);
  document.addEventListener("selectionchange", scheduleSelection);
  window.addEventListener("resize", scheduleResize);
  if (scrollEl.value && typeof ResizeObserver !== "undefined") {
    readerObserver = new ResizeObserver(schedulePaneResize);
    readerObserver.observe(scrollEl.value);
  }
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
  window.removeEventListener("beforeunload", rememberPosition);
  window.clearTimeout(rememberTimer);
  rememberPosition();
  loadToken += 1;
  document.removeEventListener("selectionchange", scheduleSelection);
  window.removeEventListener("resize", scheduleResize);
  readerObserver?.disconnect();
  window.clearTimeout(resizeTimer);
  if (selectionFrame) {
    window.cancelAnimationFrame(selectionFrame);
  }
  if (pageFrame) {
    window.cancelAnimationFrame(pageFrame);
    pageFrame = 0;
  }
  window.clearTimeout(zoomTimer);
  window.clearTimeout(pageEmitTimer);
  window.clearTimeout(textExpandTimer);
  for (const timer of quoteTimers) {
    window.clearTimeout(timer);
  }
  quoteTimers.clear();
  releaseRasters();
  observer = null;
  if (pagesEl.value) {
    clearRegionMarks(pagesEl.value);
  }
  loadingTask?.destroy();
  loadingTask = null;
  pdf = null;
});

// Render only the small crop. Upscaling the reading canvas makes individual
// indices and exponents blurry. Never allocate a complete page at this zoom.
async function renderDetail(box: PageArea, signal: AbortSignal) {
  const doc=pdf;
  if (!doc || signal.aborted || documentDigest.value!==box.digest) return;
  const page=await doc.getPage(box.page);
  if (signal.aborted || doc!==pdf) return;
  const viewport=page.getViewport({scale:1});
  const left=viewport.width*box.left/1e6, top=viewport.height*box.top/1e6;
  const w=viewport.width*(box.right-box.left)/1e6, h=viewport.height*(box.bottom-box.top)/1e6;
  if (w<=0 || h<=0) return;
  const scale=Math.min(32,1728/w,900/h);
  const canvas=document.createElement("canvas");
  canvas.width=Math.max(1,Math.ceil(w*scale));
  canvas.height=Math.max(1,Math.ceil(h*scale));
  const context=canvas.getContext("2d");
  if (!context) return;
  const task=page.render({canvas,canvasContext:context,viewport,
    transform:[scale,0,0,scale,-left*scale,-top*scale]});
  const cancel=()=>task.cancel();
  signal.addEventListener("abort",cancel,{once:true});
  try {
    await task.promise;
    if (!signal.aborted && doc===pdf && documentDigest.value===box.digest) return canvas;
  } finally {
    signal.removeEventListener("abort",cancel);
  }
}

defineExpose({ renderDetail, scrollAnchor, restorePosition, scrollToQuote, quoteResolves, scrollToPageNumber, uniqueQuote, scrollToAnchor, scrollToBookmark, setSelectedRegion, documentText, textReady, documentDigest });
</script>

<template>
  <div class="pdf-shell">
    <div
      ref="scrollEl"
      class="pdf-reader"
      :data-text-ready="textReady"
      :data-digest="documentDigest"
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
    <Teleport :to="zoomTarget ?? 'body'" :disabled="!zoomTarget">
      <div class="pdf-zoom" :class="{ 'is-docked': zoomTarget }" role="group" aria-label="缩放">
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
    </Teleport>
  </div>
</template>

<style scoped>
.pdf-shell {
  position: relative;
  height: 100%;
  /* Keep the pin column clear even when a magnified page scrolls sideways. */
  padding-left: var(--control-dense);
  background: var(--shell);
}

.pdf-reader {
  height: 100%;
  scrollbar-gutter: stable;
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
  border-radius: var(--radius-control);
  background: var(--canvas);
  box-shadow: 0 4px 14px rgb(20 32 38 / 16%);
}

.pdf-zoom.is-docked {
  position: static;
  padding: 0;
  border: 0;
  box-shadow: none;
}

.pdf-zoom button {
  min-width: var(--target-min);
  height: var(--control-dense);
  padding: 0 5px;
  border: none;
  border-radius: 4px;
  background: none;
  color: var(--muted);
  cursor: pointer;
  font-size: var(--type-meta);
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
  font-size: var(--type-ui);
}

.pdf-status.is-error {
  color: var(--danger);
}

.pdf-pages {
  /* Center a small sheet, but keep both paper edges scrollable at high zoom. */
  width: max-content;
  min-width: 100%;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 14px;
  padding: var(--space-4) var(--space-2);
}
</style>

<style>
/* The page wrapper and its text layer are built imperatively, so these rules cannot be scoped. */
.pdf-page {
  position: relative;
  flex: none;
  /* The unscaled text must not widen the scrollport when zoomed out. */
  overflow: clip;
  /* Keep deep offscreen pages out of style/layout work. Pinned pages keep
     their explicit geometry from sizePage(), so scroll offsets do not move. */
  content-visibility: auto;
  contain-intrinsic-size: auto 800px;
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
  width: 100%;
  height: 100%;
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

/* Offscreen pages keep their exact text for quotes/search, but only one
   hidden span instead of hundreds of positioned glyph spans. */
.pdf-text.is-collapsed {
  opacity: 0;
  pointer-events: none;
  user-select: none;
}
.pdf-text.is-collapsed > span {
  position: absolute;
  left: 0;
  top: 0;
  width: 1px;
  height: 1px;
  overflow: hidden;
  display: block;
  font-size: var(--type-meta);
  line-height: 1;
  white-space: nowrap;
  color: transparent;
  transform: none;
  pointer-events: none;
  user-select: none;
}
</style>
