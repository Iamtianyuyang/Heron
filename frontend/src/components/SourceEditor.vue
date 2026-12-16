<script setup lang="ts">
import { inject, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, useId, watch } from "vue";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import {
  readEditorViewMemory,
  writeEditorViewMemory,
} from "../lib/editorSession";
import type { CodeAnchor, CodeSelection } from "../lib/types";
import type { Bounds } from "../lib/blockDrawing";
import type { EditorPosition } from "../composables/useReadingHistory";
import type { CodeJump } from "../composables/useNavigation";
import type { LineAnchor } from "../lib/connectorGeometry";
import type { CodeRangeAnchor } from "../lib/regionFrames";
import {
  hasHorizontalOverflow as contentOverflows,
  horizontalScrollbarGeometry,
} from "../lib/editorLayout";
import { monaco, MONACO_THEME } from "../lib/monaco";
import { languageFor, codeMetrics } from "../lib/codeDisplay";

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
  editable?: boolean;
  openPaths: string[];
  projectRoot: string;
  canCopyLocation?: (path: string, root: string) => boolean;
  copyContextGeneration?: () => number;
  copyContextIdentity?: () => readonly [string | undefined, string | null];
  /** Reads the primary Monaco selection at menu time; it can cover more than one range. */
  primarySelection?: () => CodeSelection | null;
  marks?: CodeMark[];
  wrapLines?: boolean;
  revealTarget?: Pick<CodeAnchor, "path" | "start" | "startColumn"> | null;
  jump?: CodeJump | null;
}>();

const emit = defineEmits<{
  line: [line: number];
  jumped: [target: CodeJump];
  change: [path: string, text: string];
  save: [];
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

let lastMetrics: { fontSize: number; lineHeight: number } | undefined;

function refreshCodeMetrics() {
  if (!editor || !host.value || !host.value.isConnected) return;
  const next = codeMetrics(host.value);
  if (next.fontSize === lastMetrics?.fontSize && next.lineHeight === lastMetrics.lineHeight) return;
  lastMetrics = next;
  editor.updateOptions(next);
  emit("scroll");
}

function createEditor() {
  if (!host.value) {
    return;
  }
  const initial = ensureModel(props.path, props.content);
  currentPath = props.path;
  lastMetrics = codeMetrics(host.value);
  editor = monaco.editor.create(host.value, {
    model: initial,
    theme: MONACO_THEME,
    readOnly: !props.editable,
    domReadOnly: !props.editable,
    ariaLabel: `源码：${props.path}`,
    automaticLayout: true,
    lineNumbers: "on",
    lineNumbersMinChars: 3,
    // Reserve the margin for link endpoints outside the line numbers.
    glyphMargin: true,
    folding: true,
    minimap: { enabled: false },
    renderLineHighlight: "line",
    renderWhitespace: "none",
    scrollBeyondLastLine: false,
    wordWrap: props.wrapLines ? "on" : "off",
    wrappingIndent: "indent",
    overviewRulerLanes: 0,
    hideCursorInOverviewRuler: true,
    stickyScroll: { enabled: false },
    smoothScrolling: false,
    contextmenu: true,
    fontFamily:
      '"Heron Mono", "JetBrains Mono", Consolas, "Cascadia Mono", monospace',
    ...lastMetrics,
    padding: { top: 10, bottom: 24 },
    scrollbar: {
      verticalScrollbarSize: 10,
      horizontal: "hidden",
    },
  });
  editor.onDidChangeModelContent(event => {
    if (event.isFlush || !props.editable || currentPath !== props.path) return;
    const model = editor?.getModel();
    if (!model) return;
    const text = model.getValue(undefined, true);
    modelContent.set(props.path, text);
    emit("change", props.path, text);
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
    if ((event.ctrlKey || event.metaKey) && event.browserEvent.key.toLowerCase() === "s") {
      event.preventDefault();
      emit("save");
      return;
    }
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
 * Use Monaco's vertical line offsets for block bounds. Asking for a glyph's
 * column X can flush the editor's pending render. Only a symbol needs that.
 * The bottom offset includes the final visual row of a wrapped logical line.
 */
function getLineAnchor(
  line: number,
  measured?: DOMRect,
  metrics?: Pick<monaco.editor.EditorLayoutInfo, "height" | "contentLeft">,
): LineAnchor | null {
  const model = editor?.getModel();
  const node = editor?.getDomNode();
  if (!editor || !model || !node) return null;
  const lineNumber = Math.min(Math.max(1, Math.round(line)), model.getLineCount());
  const rect = measured ?? node.getBoundingClientRect();
  const layout = metrics ?? editor.getLayoutInfo();
  const start = editor.getTopForLineNumber(lineNumber);
  const top = start - editor.getScrollTop();
  const height = editor.getBottomForLineNumber(lineNumber) - start;
  const visible = top + height > 0 && top < layout.height;
  return {
    top: rect.top + top,
    left: layout.contentLeft - editor.getScrollLeft(),
    height,
    visible,
    side: visible ? null : top + height <= 0 ? "above" : "below",
    viewportTop: rect.top,
    viewportBottom: rect.bottom,
  };
}

/**
 * Measured start and end lines for a linked range. The editor node supplies
 * the viewport bounds so a frame overlay can clip the range like the panes do.
 */
function getRangeAnchor(start: number, end: number, code?: Pick<CodeAnchor, "startColumn" | "endColumn">): CodeRangeAnchor | null {
  if (!editor) {
    return null;
  }
  const node = editor.getDomNode();
  if (!node) return null;
  const rect = node.getBoundingClientRect();
  const layout=editor.getLayoutInfo();
  const startLine = getLineAnchor(start,rect,layout);
  const endLine = start===end ? startLine : getLineAnchor(end,rect,layout);
  if (!startLine || !endLine) return null;
  let span: { left: number; right: number } | undefined;
  let glyphLine: LineAnchor | undefined;
  // A rectangular drag can start/end on the middle visual row of a wrapped line.
  // Keep the exact first and last row instead of extending into the hidden suffix.
  let first=startLine, last=endLine;
  const model=editor.getModel();
  if (start!==end && model && code?.startColumn && code.endColumn) {
    const origin = rect.top - editor.getScrollTop();
    if (code.startColumn > 1) {
      first = { ...first, top: origin + editor.getTopForPosition(start,code.startColumn),
        height: editor.getLineHeightForPosition({lineNumber:start,column:code.startColumn}) };
    }
    if (code.endColumn > 1 && code.endColumn < model.getLineMaxColumn(end)) {
      last = { ...last, top: origin + editor.getTopForPosition(end,code.endColumn),
        height: editor.getLineHeightForPosition({lineNumber:end,column:code.endColumn}) };
    }
  }
  if (startLine.visible && code?.startColumn && code.endColumn && start === end &&
      (code.startColumn > 1 || code.endColumn < (editor.getModel()?.getLineMaxColumn(start) ?? 1))) {
    const begin = editor.getScrolledVisiblePosition({ lineNumber: start, column: code.startColumn });
    const finish = editor.getScrolledVisiblePosition({ lineNumber: end, column: code.endColumn });
    if (begin && finish && begin.top === finish.top && finish.left > begin.left) {
      span = { left: rect.left + begin.left, right: rect.left + finish.left };
      // A model line can wrap above or below this occurrence. Limit a
      // single-row mark and its resize grips to the row holding the token.
      const top = rect.top + begin.top;
      const visible = top < rect.bottom && top + begin.height > rect.top;
      glyphLine = { ...startLine, top, height:begin.height, visible,
        side:visible ? null : top < rect.top ? "above" : "below" };
    }
  }
  return {
    span,
    start: glyphLine ?? first,
    end: glyphLine ?? last,
    textOrigin:rect.left+layout.contentLeft-editor.getScrollLeft(),
    em:lastMetrics?.fontSize,
    contentLeft: rect.left + layout.contentLeft,
    lineNumbersLeft: rect.left + layout.lineNumbersLeft,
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

/** Ask Monaco which exact occurrence was clicked. Gutter and trailing whitespace have no word. */
function wordAtPoint(x: number, y: number): CodeSelection | null {
  const target = editor?.getTargetAtClientPoint(x, y);
  if (!editor || target?.type !== monaco.editor.MouseTargetType.CONTENT_TEXT || !target.position) return null;
  const model = editor.getModel();
  const word = model?.getWordAtPosition(target.position);
  if (!word) return null;
  const lineNumber = target.position.lineNumber;
  const node = editor.getDomNode();
  const left = editor.getScrolledVisiblePosition({ lineNumber, column: word.startColumn });
  const right = editor.getScrolledVisiblePosition({ lineNumber, column: word.endColumn });
  if (!node || !left || !right) return null;
  const localX = x - node.getBoundingClientRect().left;
  if (left.top === right.top && (localX < left.left || localX > right.left)) return null;
  return {
    path: currentPath ?? props.path, startLine: lineNumber, endLine: lineNumber,
    startColumn: word.startColumn, endColumn: word.endColumn, text: word.word,
  };
}

/** Map a pointer box through Monaco's view model, including wrapped rows. */
function selectionForBox(box: Bounds, precise = false): CodeSelection | null {
  const node = editor?.getDomNode();
  const model = editor?.getModel();
  if (!editor || !node || !model) return null;
  const bounds = node.getBoundingClientRect();
  const layout = editor.getLayoutInfo();
  const point = (x: number, y: number) => editor!.getTargetAtClientPoint(
    Math.min(bounds.right - 16, Math.max(bounds.left + layout.contentLeft + 1, x)),
    Math.max(bounds.top + 1, Math.min(y, bounds.bottom - 2)),
  )?.position;
  const first = point(box.left, box.top);
  const last = point(box.right, box.bottom);
  if (!first || !last) return null;
  let startLine = first.lineNumber;
  let endLine = last.lineNumber;
  while (startLine < endLine && !model.getLineContent(startLine).trim()) startLine++;
  while (endLine > startLine && !model.getLineContent(endLine).trim()) endLine--;
  const sameRow=startLine===endLine;
  const startColumn=precise && startLine===first.lineNumber &&
    (sameRow || first.column<model.getLineMaxColumn(startLine)) ? first.column : 1;
  const endColumn=precise && endLine===last.lineNumber && last.column>1
    ? last.column : model.getLineMaxColumn(endLine);
  if (precise && sameRow && (startColumn>=endColumn || last.column===1)) return null;
  return {
    path: currentPath ?? props.path, startLine, endLine, startColumn, endColumn,
    text: model.getValueInRange({ startLineNumber: startLine, startColumn, endLineNumber: endLine, endColumn }),
  };
}

function saveCurrentView() {
  saveViewState(currentPath);
}

// This instance owns the visible source model. Read-only excerpts and diffs
// cannot consume navigation, even when their text is identical.
function revealJump() {
  const jump = props.jump;
  const model = editor?.getModel();
  if (!editor || !model || !jump || currentPath !== jump.path || currentPath !== props.path) return;
  const position = model.validatePosition({ lineNumber: jump.line, column: 1 });
  const selection = jump.selection;
  let range: monaco.Range | undefined;
  if (selection?.path === currentPath && selection.startColumn && selection.endColumn &&
      model.getValue() === props.content) {
    const requested = new monaco.Range(
      selection.startLine, selection.startColumn, selection.endLine, selection.endColumn,
    );
    const valid = model.validateRange(requested);
    if (valid.equalsRange(requested) &&
        model.getValueInRange(valid).replace(/\r\n?/g, "\n") === selection.text.replace(/\r\n?/g, "\n")) {
      range = valid;
    }
  }
  if (range) editor.setSelection(range);
  else editor.setPosition(position);
  editor.revealLineInCenter(position.lineNumber);
  editor.focus();
  emit("jumped", jump);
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
  const position = model.validatePosition({ lineNumber: target.start, column: target.startColumn ?? 1 });
  editor.setPosition(position);
  // A comparison starts at the function signature. Leave a little context
  // above it and keep the implementation visible when lines wrap.
  const at = editor.getScrolledVisiblePosition(position);
  if (!at) editor.revealLineInCenter(position.lineNumber);
  else {
    const layout = editor.getLayoutInfo();
    const x = editor.getScrollLeft() + at.left - layout.contentLeft;
    editor.setScrollPosition({
      scrollTop: Math.max(0, editor.getScrollTop() + at.top - Math.min(88, layout.height * .14)),
      scrollLeft: target.startColumn && x > layout.contentWidth * .65 ? x - layout.contentWidth * .22 : 0,
    });
  }
}

onMounted(() => {
  createEditor();
  revealRequestedLine();
  revealJump();
  window.addEventListener("beforeunload", saveCurrentView);
  window.addEventListener("resize", refreshCodeMetrics);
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
  () => [props.path, props.content, props.jump] as const,
  ([path, content, jump]) => {
    if (currentPath !== path || modelContent.get(path) !== content) {
      activate(path, content);
      revealRequestedLine();
    }
    if (jump) revealJump();
  },
  { flush: "post" },
);

watch(() => props.revealTarget, revealRequestedLine);
watch(() => [props.editable, props.path] as const, ([editable, path]) => {
  editor?.updateOptions({ readOnly: !editable, domReadOnly: !editable, ariaLabel: `源码：${path}` });
});
watch(() => props.wrapLines, wrap => {
  editor?.updateOptions({ wordWrap: wrap ? "on" : "off" });
  syncHorizontalOverflow();
  emit("scroll");
});

// KeepAlive detaches the reader. Monaco can rewrap at zero width while it is hidden.
let suspended: { path: string; view: monaco.editor.ICodeEditorViewState; target: typeof props.revealTarget } | null = null;
onDeactivated(() => {
  const view = editor?.saveViewState();
  suspended = view && currentPath ? { path: currentPath, view, target: props.revealTarget } : null;
});
onActivated(() => {
  refreshCodeMetrics();
  const saved = suspended;
  suspended = null;
  if (!editor || !saved || currentPath !== saved.path || props.revealTarget !== saved.target) return;
  editor.layout();
  editor.restoreViewState(saved.view);
  emit("scroll");
});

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
  window.removeEventListener("resize", refreshCodeMetrics);
  destroyEditor();
});

function readingPosition(): EditorPosition | undefined {
  const state = editor?.saveViewState();
  if (currentPath && state) return { path: currentPath, state };
}
function restoreReadingPosition(saved: EditorPosition) {
  if (!editor?.getModel() || saved.path !== currentPath) return false;
  editor.restoreViewState(saved.state);
  return true;
}

defineExpose({
  readingPosition, restoreReadingPosition,
  relayout,
  getLineAnchor,
  getRangeAnchor,
  selectionForBox,
  wordAtPoint,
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
  height: 12px;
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
  font-size: var(--type-meta);
}
</style>
