<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { monaco, MONACO_THEME } from "../lib/monaco";

const props = defineProps<{
  path: string;
  original: string;
  modified: string;
  newFile?: boolean;
}>();

const editorHost = ref<HTMLDivElement | null>(null);
let diffEditor: monaco.editor.IStandaloneDiffEditor | null = null;
let plainEditor: monaco.editor.IStandaloneCodeEditor | null = null;
let originalModel: monaco.editor.ITextModel | null = null;
let modifiedModel: monaco.editor.ITextModel | null = null;
let renderedAddedOnly: boolean | null = null;
let decorationIds: string[] = [];
let decorationCollection: monaco.editor.IEditorDecorationsCollection | null = null;

const editorOptions = {
  theme: MONACO_THEME,
  readOnly: true,
  automaticLayout: true,
  minimap: { enabled: false },
  lineNumbers: "on" as const,
  folding: false,
  renderLineHighlight: "none" as const,
  scrollBeyondLastLine: false,
  overviewRulerLanes: 0,
  hideCursorInOverviewRuler: true,
  renderOverviewRuler: false,
  fontFamily:
    '"Heron Mono", "JetBrains Mono", Consolas, "Cascadia Mono", monospace',
  fontSize: 12.5,
  lineHeight: 20,
  padding: { top: 8, bottom: 12 },
  scrollbar: { verticalScrollbarSize: 8, horizontalScrollbarSize: 8 },
};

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

function disposeEditors() {
  decorationCollection?.clear();
  decorationCollection = null;
  diffEditor?.dispose();
  plainEditor?.dispose();
  diffEditor = null;
  plainEditor = null;
  renderedAddedOnly = null;
  decorationIds = [];
}

const addedOnly = computed(() => props.newFile === true || props.original === "");
const compactHeight = computed(() => {
  const lines = props.modified.replace(/\r?\n$/, "").split(/\r?\n/).length;
  return Math.min(190, Math.max(64, lines * 20 + 16));
});

function decorateAddedLines() {
  if (!plainEditor || !addedOnly.value) return;
  const Range = (
    monaco as unknown as {
      Range?: new (startLineNumber: number, startColumn: number, endLineNumber: number, endColumn: number) => monaco.Range;
    }
  ).Range;
  if (!Range || typeof plainEditor.deltaDecorations !== "function") return;
  const lines = plainEditor.getModel()?.getLineCount() ?? 1;
  const decorations = [
    {
      range: new Range(1, 1, lines, 1),
      options: {
        isWholeLine: true,
        inlineClassName: "diff-added-line",
        linesDecorationsClassName: "diff-added-gutter",
      },
    },
  ];
  if (typeof plainEditor.createDecorationsCollection === "function") {
    decorationCollection?.clear();
    decorationCollection = plainEditor.createDecorationsCollection(decorations);
    return;
  }
  decorationIds = plainEditor.deltaDecorations(decorationIds, decorations);
}

function destroyDiff() {
  disposeEditors();
  originalModel?.dispose();
  modifiedModel?.dispose();
  originalModel = null;
  modifiedModel = null;
}

function ensureEditor() {
  if (renderedAddedOnly === addedOnly.value && (diffEditor || plainEditor)) {
    decorateAddedLines();
    return;
  }
  disposeEditors();
  if (!editorHost.value || !originalModel || !modifiedModel) {
    return;
  }
  renderedAddedOnly = addedOnly.value;
  if (addedOnly.value) {
    plainEditor = monaco.editor.create(editorHost.value, {
      ...editorOptions,
      model: modifiedModel,
      domReadOnly: true,
      ariaLabel: "新增内容预览",
    });
    decorateAddedLines();
    return;
  }
  diffEditor = monaco.editor.createDiffEditor(editorHost.value, {
    ...editorOptions,
    originalEditable: false,
    renderSideBySide: false,
    useInlineViewWhenSpaceIsLimited: true,
  });
  diffEditor.setModel({ original: originalModel, modified: modifiedModel });
}

function applyContent() {
  if (!originalModel || !modifiedModel) {
    return;
  }
  const addedOnly = props.newFile === true || props.original === "";
  if (renderedAddedOnly !== addedOnly) {
    disposeEditors();
  }
  const language = languageFor(props.path);
  monaco.editor.setModelLanguage(originalModel, language);
  monaco.editor.setModelLanguage(modifiedModel, language);
  if (originalModel.getValue() !== props.original) {
    originalModel.setValue(props.original);
  }
  if (modifiedModel.getValue() !== props.modified) {
    modifiedModel.setValue(props.modified);
  }
  decorateAddedLines();
  ensureEditor();
}

function createDiff() {
  destroyDiff();
  if (!editorHost.value) {
    return;
  }
  const language = languageFor(props.path);
  originalModel = monaco.editor.createModel(props.original, language);
  modifiedModel = monaco.editor.createModel(props.modified, language);
  ensureEditor();
}

onMounted(() => {
  createDiff();
});
watch(() => [props.path, props.original, props.modified, props.newFile], applyContent);
onBeforeUnmount(() => {
  destroyDiff();
});
</script>

<template>
  <div
    ref="host"
    class="diff-viewer"
    :class="{ 'is-added-only': addedOnly }"
    :style="addedOnly ? { height: `${compactHeight}px` } : undefined"
  >
    <span v-if="newFile === true" class="diff-new-file-badge">新增文件</span>
    <div ref="editorHost" class="diff-editor-host" />
  </div>
</template>

<style scoped>
.diff-viewer {
  position: relative;
  overflow: hidden;
}

.diff-editor-host {
  position: absolute;
  inset: 0;
}

.diff-new-file-badge {
  position: absolute;
  z-index: 2;
  top: 6px;
  right: 8px;
  padding: 2px 6px;
  border: 1px solid var(--success-border, color-mix(in srgb, var(--success, #2f7d4f) 35%, transparent));
  border-radius: 999px;
  background: var(--success-soft, color-mix(in srgb, var(--success, #2f7d4f) 10%, transparent));
  color: var(--success, #2f7d4f);
  font: 9px var(--mono);
  pointer-events: none;
}

:deep(.diff-added-line) {
  background: color-mix(in srgb, var(--success, #2f7d4f) 9%, transparent);
}

:deep(.diff-added-gutter) {
  border-left: 2px solid var(--success, #2f7d4f);
}
</style>
