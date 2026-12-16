<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { monaco, MONACO_THEME } from "../lib/monaco";
import { languageFor, codeMetrics } from "../lib/codeDisplay";

const props = defineProps<{
  path: string;
  original: string;
  modified: string;
  newFile?: boolean;
  focusChange?: boolean;
  firstLine?: number;
  sideBySide?: boolean;
  modifiedPath?: string;
  modifiedFirstLine?: number;
  editableDraft?:boolean;
  wrap?:boolean;
}>();
const emit=defineEmits<{draft:[text:string];save:[]}>();

const editorHost = ref<HTMLDivElement | null>(null);
let diffEditor: monaco.editor.IStandaloneDiffEditor | null = null;
let diffView: monaco.editor.IDiffEditorViewModel | null = null;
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


function disposeEditors() {
  decorationCollection?.clear();
  decorationCollection = null;
  // A rapid switch can dispose both text models while a worker still
  // references their URIs. Own the view model and cancel its work first.
  diffEditor?.setModel(null);
  diffView?.dispose();
  diffView = null;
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
    ...(props.sideBySide ? { ...codeMetrics(editorHost.value),renderIndicators:false,renderMarginRevertIcon:false } : {}),
    originalEditable: false,
    readOnly:!props.editableDraft,
    ...(props.editableDraft ? {originalAriaLabel:"旧版实现，只读",modifiedAriaLabel:"新版实现草稿"} : {}),
    diffWordWrap: props.focusChange || props.wrap ? "on" : "inherit",
    ...(props.wrap ? {wordWrap:"on",wrappingIndent:"same"} as const : {}),
    ...(props.firstLine ? { lineNumbers: (n: number) => String(n + props.firstLine! - 1) } : {}),
    renderSideBySide: !!props.sideBySide,
    useInlineViewWhenSpaceIsLimited: !props.sideBySide,
  });
  if (props.focusChange) {
    const instance = diffEditor;
    instance.onDidUpdateDiff(() => {
      const change = instance.getLineChanges()?.[0];
      if (change) instance.getModifiedEditor().revealLineInCenter(Math.max(1, change.modifiedStartLineNumber));
    });
  }
  diffView = diffEditor.createViewModel({ original: originalModel, modified: modifiedModel });
  diffEditor.setModel(diffView);
  if (props.editableDraft) {
    const editor=diffEditor.getModifiedEditor();
    editor.onDidChangeModelContent(()=>emit("draft",editor.getValue()));
    editor.addCommand(monaco.KeyMod.CtrlCmd|monaco.KeyCode.KeyS,()=>emit("save"));
  }
  if (props.sideBySide && props.modifiedFirstLine) {
    diffEditor.getModifiedEditor().updateOptions({lineNumbers:(n:number)=>String(n+props.modifiedFirstLine!-1)});
  }
}

function applyContent() {
  if (!originalModel || !modifiedModel) {
    return;
  }
  const addedOnly = props.newFile === true || props.original === "";
  if (renderedAddedOnly !== addedOnly) {
    disposeEditors();
  }
  if(props.editableDraft && originalModel.getValue()===props.original && modifiedModel.getValue()===props.modified)return;
  const language = languageFor(props.path);
  monaco.editor.setModelLanguage(originalModel, language);
  monaco.editor.setModelLanguage(modifiedModel, languageFor(props.modifiedPath ?? props.path));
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
  modifiedModel = monaco.editor.createModel(props.modified, languageFor(props.modifiedPath ?? props.path));
  ensureEditor();
}

onMounted(() => {
  createDiff();
});
watch(() => [props.path, props.modifiedPath, props.original, props.modified, props.newFile], applyContent);
watch(() => [props.firstLine,props.modifiedFirstLine,props.sideBySide,props.editableDraft,props.wrap],createDiff);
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
  font: var(--type-meta) var(--mono);
  pointer-events: none;
}

:deep(.diff-added-line) {
  background: color-mix(in srgb, var(--success, #2f7d4f) 9%, transparent);
}

:deep(.diff-added-gutter) {
  border-left: 2px solid var(--success, #2f7d4f);
}
</style>
