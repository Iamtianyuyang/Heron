<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  readEditorViewMemory,
  writeEditorViewMemory,
} from "../lib/editorSession";
import type { CodeAnchor, CodeSelection } from "../lib/types";
import type { LineAnchor } from "../lib/connectorGeometry";
import { monaco } from "../lib/monaco";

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
  marks?: CodeMark[];
  revealTarget?: Pick<CodeAnchor, "path" | "start"> | null;
}>();

const emit = defineEmits<{
  line: [line: number];
  selection: [selection: CodeSelection];
  scroll: [];
}>();

const host = ref<HTMLDivElement | null>(null);
let editor: monaco.editor.IStandaloneCodeEditor | null = null;
let currentPath: string | null = null;
let revealedTarget: typeof props.revealTarget;
let markCollection: monaco.editor.IEditorDecorationsCollection | null = null;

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
    endLine: selection.endLineNumber,
    text,
  });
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
}

function createEditor() {
  if (!host.value) {
    return;
  }
  const initial = ensureModel(props.path, props.content);
  currentPath = props.path;
  editor = monaco.editor.create(host.value, {
    model: initial,
    theme: "heron-light",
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
      '"JetBrains Mono", Consolas, "SFMono-Regular", "Cascadia Mono", "Courier New", monospace',
    fontSize: 13,
    lineHeight: 22,
    padding: { top: 10, bottom: 24 },
    scrollbar: {
      verticalScrollbarSize: 10,
      horizontalScrollbarSize: 10,
    },
  });
  editor.onDidChangeCursorSelection(emitSelection);
  editor.onDidScrollChange(() => emit("scroll"));
  editor.onDidLayoutChange(() => emit("scroll"));
  applyMarks();
  restoreRememberedView(props.path);
  emitSelection();
}

function destroyEditor() {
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

onMounted(() => {
  createEditor();
  revealRequestedLine();
  window.addEventListener("beforeunload", saveCurrentView);
});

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
  window.removeEventListener("beforeunload", saveCurrentView);
  destroyEditor();
});

defineExpose({ relayout, getLineAnchor });
</script>

<template>
  <div ref="host" class="code-editor" />
</template>
