<script setup lang="ts">
import { inject, nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from "vue";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import {
  readEditorViewMemory,
  writeEditorViewMemory,
} from "../lib/editorSession";
import type { CodeAnchor, CodeSelection } from "../lib/types";
import type { LineAnchor } from "../lib/connectorGeometry";
import type { CodeRangeAnchor } from "../lib/regionFrames";
import {
  hasHorizontalOverflow as contentOverflows,
  horizontalScrollbarGeometry,
} from "../lib/editorLayout";
import { monaco } from "../lib/monaco";

function monacoThemeName(): "heron-paper" | "heron-console" {
  return document.documentElement.dataset.theme === "console"
    ? "heron-console"
    : "heron-paper";
}

export interface CodeMark {
  id: string;
  path: string;
  start: number;
  end: number;
  tone: number;
}

const props = defineProps<{
  path: string;
  content: string;
  openPaths: string[];
  projectRoot: string;
  canCopyLocation?: (path: string, root: string) => boolean;
  copyContextGeneration?: () => number;
  copyContextIdentity?: () => readonly [string | undefined, string | null];
  /** Reads the primary Monaco selection at menu time; it can cover more than one range. */
  primarySelection?: () => CodeSelection | null;
  marks?: CodeMark[];
  revealTarget?: Pick<CodeAnchor, "path" | "start"> | null;
}>();

const emit = defineEmits<{
  line: [line: number];
  selection: [selection: CodeSelection];
  scroll: [];
  contextmenu: [position: { x: number; y: number }];
}>();

const bridge = inject(BridgeKey, null);
const copyNotice = ref("");
const editorProjectRoot = props.projectRoot;
let copyGeneration = 0;
const host = ref<HTMLDivElement | null>(null);
const viewportId = `source-viewport-${useId()}`;
const hasHorizontalOverflow = ref(false);
const scrollTrack = ref<HTMLElement | null>(null);
const scrollThumb = ref({ width: 0, left: 0 });
const scrollRange = ref({ max: 0, now: 0 });
const scrollFocused = ref(false);
let scrollDrag: {
  pointerId: number;
  startX: number;
  startScroll: number;
  max: number;
  thumbWidth: number;
} | null = null;
let editor: monaco.editor.IStandaloneCodeEditor | null = null;
let currentPath: string | null = null;
let revealedTarget: typeof props.revealTarget;
let markCollection: monaco.editor.IEditorDecorationsCollection | null = null;
let copyLocationAction: monaco.IDisposable | null = null;

const models = new Map<string, monaco.editor.ITextModel>();
const modelContent = new Map<string, string>();
const viewStates = new Map<string, monaco.editor.ICodeEditorViewState | null>();
const savedViewStates = readEditorViewMemory(props.projectRoot);
const MAX_REMEMBERED_VIEWS = 60;

for (const [path, state] of Object.entries(savedViewStates)) {
  viewStates.set(path, state as unknown as monaco.editor.ICodeEditorViewState);
}

function languageFor(path: string): string {
  const lower = path.toLowerCase();
  if (lower.endsWith(".py") || lower.endsWith(".pyi")) {
    return "python";
  }
  if (lower.endsWith(".md") || lower.endsWith(".markdown")) {
    return "markdown";
  }
  return "plaintext";
}

function ensureModel(path: string, content: string): monaco.editor.ITextModel {
  const existing = models.get(path);
  if (existing) {
    if (modelContent.get(path) !== content) {
      if (existing.getValue() !== content) {
        const isCurrent = editor?.getModel() === existing;
        const view = isCurrent ? editor?.saveViewState() : null;
        existing.setValue(content);
        if (view) {
          editor?.restoreViewState(view);
        }
      }
      modelContent.set(path, content);
    }
    return existing;
  }
  const model = monaco.editor.createModel(content, languageFor(path));
  models.set(path, model);
  modelContent.set(path, content);
  return model;
}

function applyMarks() {
  if (!editor || !editor.getModel()) {
    return;
  }
  if (!markCollection) {
    markCollection = editor.createDecorationsCollection([]);
  }
  const next = (props.marks ?? [])
      .filter(
        (mark) =>
          mark.path === currentPath &&
          mark.start >= 1 &&
          mark.end >= mark.start,
      )
      .map((mark) => ({
        range: new monaco.Range(mark.start, 1, mark.end, 1),
        options: {
          isWholeLine: true,
          className: `heron-code-region tone-${mark.tone}`,
          inlineClassName: `heron-code-region tone-${mark.tone}`,
          linesDecorationsClassName: `heron-code-bar tone-${mark.tone}`,
        },
      }));
  markCollection.set(next);
}

function emitSelection() {
  if (!editor) {
    return;
  }
  const selection = editor.getSelection();
  if (!selection) {
    return;
  }
  emit("line", selection.positionLineNumber);
  const text =
    selection.isEmpty() || !editor.getModel()
      ? ""
      : editor.getModel()!.getValueInRange(selection);
  emit("selection", {
    path: currentPath ?? props.path,
    startLine: selection.startLineNumber,
    startColumn: selection.startColumn,
    endLine: selection.endLineNumber,
    endColumn: selection.endColumn,
    text,
  });
}

/** The primary selection, including columns; the Vue state also carries it. */
function selectionOf(selection: monaco.Selection): CodeSelection {
  return {
    path: currentPath ?? props.path,
    startLine: selection.startLineNumber,
    startColumn: selection.startColumn,
    endLine: selection.endLineNumber,
    endColumn: selection.endColumn,
    text: selection.isEmpty() || !editor?.getModel() ? "" : editor.getModel()!.getValueInRange(selection),
  };
}

function saveViewState(path: string | null) {
  if (!editor || !path) {
    return;
  }
  const state = editor.saveViewState();
  viewStates.delete(path);
  viewStates.set(path, state);
  if (state) {
    delete savedViewStates[path];
    savedViewStates[path] = state as unknown as Record<string, unknown>;
    writeEditorViewMemory(props.projectRoot, savedViewStates);
  }
  while (viewStates.size > MAX_REMEMBERED_VIEWS) {
    const oldest = viewStates.keys().next().value;
    if (typeof oldest !== "string") {
      break;
    }
    viewStates.delete(oldest);
  }
}

function pruneModels() {
  const open = new Set(props.openPaths);
  for (const [path, model] of models) {
    if (path === currentPath || open.has(path)) {
      continue;
    }
    model.dispose();
    models.delete(path);
    modelContent.delete(path);
  }
}

function restoreRememberedView(path: string): boolean {
  if (!editor) {
    return false;
  }
  const state = viewStates.get(path);
  if (!state) {
    return false;
  }
  try {
    editor.restoreViewState(state);
    return true;
  } catch {
    viewStates.delete(path);
    return false;
  }
}

function activate(path: string, content: string) {
  if (!editor) {
    return;
  }
  const model = ensureModel(path, content);
  if (path === currentPath) {
    if (editor.getModel() !== model) {
      editor.setModel(model);
    }
    applyMarks();
    emitSelection();
    syncHorizontalOverflow();
    return;
  }
  saveViewState(currentPath);
  currentPath = path;
  markCollection?.clear();
  markCollection = null;
  editor.setModel(model);
  if (!restoreRememberedView(path)) {
    editor.setPosition({ lineNumber: 1, column: 1 });
    editor.setScrollPosition({ scrollTop: 0, scrollLeft: 0 });
  }
  pruneModels();
  applyMarks();
  emitSelection();
  syncHorizontalOverflow();
}

/** A constant horizontal scrollbar needs a stable, visible overflow state. */
function syncHorizontalOverflow() {
  if (
    !editor ||
    typeof editor.getScrollWidth !== "function" ||
    typeof editor.getLayoutInfo !== "function"
  ) {
    hasHorizontalOverflow.value = false;
    return;
  }
  const layout = editor.getLayoutInfo();
  const contentWidth = editor.getScrollWidth();
  const overflow = contentOverflows(contentWidth, layout.contentWidth);
  const wasOverflow = hasHorizontalOverflow.value;
  hasHorizontalOverflow.value = overflow;
  if (!overflow) {
    scrollThumb.value = { width: 0, left: 0 };
    scrollRange.value = { max: 0, now: 0 };
    scrollFocused.value = false;
    scrollDrag = null;
    return;
  }
  const trackWidth = scrollTrack.value?.clientWidth ?? Math.max(0, layout.contentWidth - 10);
  const scrollLeft = editor.getScrollLeft();
  const geometry = horizontalScrollbarGeometry(
    contentWidth,
    layout.contentWidth,
    scrollLeft,
    trackWidth,
  );
  scrollThumb.value = { width: geometry.thumbWidth, left: geometry.thumbLeft };
  scrollRange.value = { max: geometry.maxScroll, now: Math.min(geometry.maxScroll, Math.max(0, scrollLeft)) };
  if (!wasOverflow) void nextTick(syncHorizontalOverflow);
}

function onHorizontalScrollPointerDown(event: PointerEvent) {
  if (!editor || !scrollTrack.value || event.button !== 0 || scrollDrag) return;
  const track = scrollTrack.value.getBoundingClientRect();
  const thumbStart = track.left + scrollThumb.value.left;
  const thumbEnd = thumbStart + scrollThumb.value.width;
  if (event.clientX < thumbStart || event.clientX > thumbEnd) {
    const maxLeft = Math.max(1, track.width - scrollThumb.value.width);
    const ratio = Math.min(1, Math.max(0,
      (event.clientX - track.left - scrollThumb.value.width / 2) / maxLeft));
    editor.setScrollLeft(ratio * scrollRange.value.max);
    syncHorizontalOverflow();
    return;
  }
  scrollDrag = {
    pointerId: event.pointerId,
    startX: event.clientX,
    startScroll: editor.getScrollLeft(),
    max: scrollRange.value.max,
    thumbWidth: scrollThumb.value.width,
  };
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  event.preventDefault();
}

function onHorizontalScrollPointerMove(event: PointerEvent) {
  if (!editor || !scrollDrag || scrollDrag.pointerId !== event.pointerId) return;
  const track = scrollTrack.value?.getBoundingClientRect();
  if (!track) return;
  const maxLeft = Math.max(1, track.width - scrollDrag.thumbWidth);
  const delta = (event.clientX - scrollDrag.startX) / maxLeft;
  editor.setScrollLeft(scrollDrag.startScroll + delta * scrollDrag.max);
  syncHorizontalOverflow();
}

function onHorizontalScrollPointerUp(event: PointerEvent) {
  if (!scrollDrag || scrollDrag.pointerId !== event.pointerId) return;
  scrollDrag = null;
}

function onHorizontalScrollKeydown(event: KeyboardEvent) {
  if (!editor) return;
  const step = event.shiftKey ? 240 : 48;
  const current = editor.getScrollLeft();
  let next: number;
  switch (event.key) {
    case "Home": next = 0; break;
    case "End": next = scrollRange.value.max; break;
    case "ArrowLeft": next = current - step; break;
    case "ArrowRight": next = current + step; break;
    default: return;
  }
  editor.setScrollLeft(next);
  syncHorizontalOverflow();
  event.preventDefault();
  event.stopPropagation();
}

function createEditor() {
  if (!host.value) {
    return;
  }
  const initial = ensureModel(props.path, props.content);
  currentPath = props.path;
  editor = monaco.editor.create(host.value, {
    model: initial,
    theme: monacoThemeName(),
    readOnly: true,
    domReadOnly: true,
    ariaLabel: `只读代码：${props.path}`,
    automaticLayout: true,
    lineNumbers: "on",
    lineNumbersMinChars: 3,
    glyphMargin: false,
    folding: false,
    minimap: { enabled: false },
    renderLineHighlight: "line",
    renderWhitespace: "none",
    scrollBeyondLastLine: false,
    wordWrap: "off",
    overviewRulerLanes: 0,
    hideCursorInOverviewRuler: true,
    stickyScroll: { enabled: false },
    smoothScrolling: false,
    contextmenu: true,
    fontFamily:
      '"Heron Mono", "JetBrains Mono", Consolas, "Cascadia Mono", monospace',
    fontSize: 12.5,
    lineHeight: 21,
    padding: { top: 10, bottom: 24 },
    scrollbar: {
      verticalScrollbarSize: 10,
      horizontal: "hidden",
    },
  });
  editor.onContextMenu((event) => {
    const selection = editor?.getSelection();
    if (!selection || selection.isEmpty()) {
      // Keep Monaco's own native menu for a cursor or empty selection.
      return;
    }
    event.event.preventDefault();
    emit("selection", selectionOf(selection));
    emit("contextmenu", { x: event.event.posx, y: event.event.posy });
  });
  editor.onKeyDown((event) => {
    const isShortcut = event.browserEvent.key === "ContextMenu" || (event.browserEvent.key === "F10" && event.browserEvent.shiftKey);
    if (!isShortcut) return;
    const selection = editor?.getSelection();
    if (!selection || selection.isEmpty()) return;
    const position = editor?.getScrolledVisiblePosition(selection.getPosition());
    if (!position) return;
    event.preventDefault();
    emit("selection", selectionOf(selection));
    const bounds = host.value?.getBoundingClientRect();
    emit("contextmenu", { x: (bounds?.left ?? 0) + position.left + 8, y: (bounds?.top ?? 0) + position.top + position.height });
  });
  copyLocationAction = editor.addAction({
    id: "heron.copyCodeLocation",
    label: "复制代码位置",
    contextMenuGroupId: "navigation",
    contextMenuOrder: 1.5,
    run: async () => {
      const selection = editor?.getSelection();
      const path = currentPath;
      if (
        !selection || !editor?.getModel() || !path || path !== props.path ||
        props.projectRoot !== editorProjectRoot ||
        (props.canCopyLocation && !props.canCopyLocation(path, editorProjectRoot))
      ) return;
      const start = selection.startLineNumber;
      const end = !selection.isEmpty() && selection.endLineNumber > start && selection.endColumn === 1
        ? selection.endLineNumber - 1
        : selection.endLineNumber;
      if (!bridge?.copyText) {
        copyNotice.value = "当前环境不支持复制。";
        return;
      }
      const generation = ++copyGeneration;
      const contextGeneration = props.copyContextGeneration?.();
      const stillCurrent = () =>
        editor && generation === copyGeneration &&
        contextGeneration === props.copyContextGeneration?.();
      try {
        await bridge.copyText(`${path}:L${start}-L${end}`);
        if (stillCurrent()) copyNotice.value = "已复制代码位置。";
      } catch (cause) {
        if (stillCurrent()) copyNotice.value = `复制失败：${errorMessage(cause)}`;
      }
    },
  });
  editor.onDidChangeCursorSelection(emitSelection);
  const onViewportChange = () => {
    syncHorizontalOverflow();
    emit("scroll");
  };
  editor.onDidScrollChange(onViewportChange);
  editor.onDidLayoutChange(onViewportChange);
  applyMarks();
  restoreRememberedView(props.path);
  emitSelection();
  syncHorizontalOverflow();
}

function destroyEditor() {
  hasHorizontalOverflow.value = false;
  scrollFocused.value = false;
  scrollDrag = null;
  copyLocationAction?.dispose();
  copyLocationAction = null;
  saveViewState(currentPath);
  if (editor) {
    editor.setModel(null);
    editor.dispose();
    editor = null;
    markCollection = null;
  }
  for (const model of models.values()) {
    model.dispose();
  }
  models.clear();
  modelContent.clear();
  currentPath = null;
}

function relayout() {
  editor?.layout();
}

/**
 * Reports where a code line currently sits in the browser viewport. Monaco
 * keeps returning a position for offscreen lines, so visibility is derived
 * from the editor layout height here.
 */
function getLineAnchor(line: number): LineAnchor | null {
  if (!editor || !editor.getModel()) {
    return null;
  }
  const node = editor.getDomNode();
  if (!node) {
    return null;
  }
  const model = editor.getModel()!;
  const lineNumber = Math.min(
    Math.max(1, Math.round(line)),
    model.getLineCount(),
  );
  const position = editor.getScrolledVisiblePosition({
    lineNumber,
    column: 1,
  });
  if (!position) {
    return null;
  }
  const rect = node.getBoundingClientRect();
  const editorHeight = editor.getLayoutInfo().height;
  const top = position.top;
  const visible = top + position.height > 0 && top < editorHeight;
  const side = visible
    ? null
    : top + position.height <= 0
      ? "above"
      : "below";
  return {
    top: rect.top + top,
    left: position.left,
    height: position.height,
    visible,
    side,
    viewportTop: rect.top,
    viewportBottom: rect.bottom,
  };
}

/**
 * Measured start and end lines for a linked range. The editor node supplies
 * the viewport bounds so a frame overlay can clip the range like the panes do.
 */
function getRangeAnchor(start: number, end: number): CodeRangeAnchor | null {
  if (!editor) {
    return null;
  }
  const node = editor.getDomNode();
  const startLine = getLineAnchor(start);
  const endLine = getLineAnchor(end);
  if (!node || !startLine || !endLine) {
    return null;
  }
  const rect = node.getBoundingClientRect();
  return {
    start: startLine,
    end: endLine,
    contentLeft: rect.left + editor.getLayoutInfo().contentLeft,
    editor: {
      left: rect.left,
      top: rect.top,
      right: rect.right,
      bottom: rect.bottom,
      width: rect.width,
      height: rect.height,
    },
  };
}

function saveCurrentView() {
  saveViewState(currentPath);
}

function revealRequestedLine() {
  const target = props.revealTarget;
  const model = editor?.getModel();
  if (
    !editor || !target || target === revealedTarget ||
    target.path !== currentPath || !model
  ) {
    return;
  }
  revealedTarget = target;
  const position = model.validatePosition({ lineNumber: target.start, column: 1 });
  editor.setPosition(position);
  editor.revealLineInCenter(position.lineNumber);
}

function syncMonacoTheme() {
  monaco.editor.setTheme(monacoThemeName());
}

onMounted(() => {
  createEditor();
  revealRequestedLine();
  window.addEventListener("beforeunload", saveCurrentView);
  window.addEventListener("heron-theme-change", syncMonacoTheme);
});

watch(
  () => props.copyContextIdentity?.(),
  () => { copyNotice.value = ""; },
  { flush: "sync" },
);

watch(
  () => [props.path, props.projectRoot] as const,
  () => {
    copyGeneration++;
    copyNotice.value = "";
  },
  { flush: "sync" },
);

watch(
  () => [props.path, props.content] as const,
  ([path, content]) => {
    activate(path, content);
    revealRequestedLine();
  },
  { flush: "post" },
);

watch(() => props.revealTarget, revealRequestedLine);

watch(
  () => props.marks,
  () => applyMarks(),
  { deep: true, flush: "post" },
);

watch(
  () => props.openPaths.slice(),
  () => {
    pruneModels();
  },
  { flush: "post" },
);

onBeforeUnmount(() => {
  copyGeneration++;
  window.removeEventListener("beforeunload", saveCurrentView);
  window.removeEventListener("heron-theme-change", syncMonacoTheme);
  destroyEditor();
});

defineExpose({
  relayout,
  getLineAnchor,
  getRangeAnchor,
  primarySelection: () => editor?.getSelection() ? selectionOf(editor.getSelection()!) : null,
});
</script>

<template>
  <div class="source-editor-root">
    <div :id="viewportId" ref="host" class="code-editor" />
    <div
      v-if="hasHorizontalOverflow"
      class="code-hscroll"
      :class="{ 'is-focused': scrollFocused }"
      role="scrollbar"
      aria-label="代码水平滚动"
      aria-orientation="horizontal"
      :aria-controls="viewportId"
      :aria-valuemin="0"
      :aria-valuemax="scrollRange.max"
      :aria-valuenow="scrollRange.now"
      tabindex="0"
      @focus="scrollFocused = true"
      @blur="scrollFocused = false"
      @pointerdown="onHorizontalScrollPointerDown"
      @pointermove="onHorizontalScrollPointerMove"
      @pointerup="onHorizontalScrollPointerUp"
      @lostpointercapture="onHorizontalScrollPointerUp"
      @keydown="onHorizontalScrollKeydown"
    >
      <div ref="scrollTrack" class="code-hscroll-track">
        <div
          class="code-hscroll-thumb"
          :style="{
            width: `${scrollThumb.width}px`,
            transform: `translateX(${scrollThumb.left}px)`,
          }"
        />
      </div>
    </div>
    <p v-if="copyNotice" class="copy-notice" role="status">{{ copyNotice }}</p>
  </div>
</template>

<style scoped>
.source-editor-root {
  position: relative;
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.code-hscroll {
  flex: none;
  height: 11px;
  display: flex;
  align-items: center;
  padding: 0 10px 0 31px;
  border-top: 1px solid var(--line);
  background: var(--canvas);
  cursor: pointer;
  touch-action: none;
}

.code-hscroll.is-focused {
  outline: 1px solid var(--accent);
  outline-offset: -1px;
}

.code-hscroll-track {
  position: relative;
  width: 100%;
  height: 8px;
  overflow: hidden;
  border-radius: 4px;
  background: var(--shell);
}

.code-hscroll-thumb {
  position: absolute;
  top: 0;
  left: 0;
  height: 8px;
  border-radius: 4px;
  background: var(--code-scroll-thumb);
}

.code-hscroll:hover .code-hscroll-thumb,
.code-hscroll.is-focused .code-hscroll-thumb {
  background: var(--code-scroll-thumb-active);
}

@media (forced-colors: active) {
  .code-hscroll-track {
    forced-color-adjust: none;
    background: Canvas;
  }

  .code-hscroll .code-hscroll-thumb,
  .code-hscroll:hover .code-hscroll-thumb,
  .code-hscroll.is-focused .code-hscroll-thumb {
    forced-color-adjust: none;
    background: CanvasText;
  }

  .code-hscroll.is-focused {
    outline-color: CanvasText;
  }
}

.copy-notice {
  position: absolute;
  right: 12px;
  bottom: 12px;
  z-index: 2;
  margin: 0;
  padding: 6px 10px;
  border: 1px solid #e3ebec;
  border-radius: 4px;
  background: #fff;
  color: #223840;
  font-size: 12px;
}
</style>
