<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { monaco } from "../lib/monaco";

function monacoThemeName(): "heron-paper" | "heron-console" {
  return document.documentElement.dataset.theme === "console"
    ? "heron-console"
    : "heron-paper";
}

const props = defineProps<{
  path: string;
  original: string;
  modified: string;
  newFile?: boolean;
}>();

const host = ref<HTMLDivElement | null>(null);
let diffEditor: monaco.editor.IStandaloneDiffEditor | null = null;
let plainEditor: monaco.editor.IStandaloneCodeEditor | null = null;
let originalModel: monaco.editor.ITextModel | null = null;
let modifiedModel: monaco.editor.ITextModel | null = null;
let renderedAddedOnly: boolean | null = null;

const editorOptions = {
  theme: monacoThemeName(),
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
  diffEditor?.dispose();
  plainEditor?.dispose();
  diffEditor = null;
  plainEditor = null;
  renderedAddedOnly = null;
}

function destroyDiff() {
  disposeEditors();
  originalModel?.dispose();
  modifiedModel?.dispose();
  originalModel = null;
  modifiedModel = null;
}

function ensureEditor() {
  const addedOnly = props.newFile === true || props.original === "";
  if (renderedAddedOnly === addedOnly && (diffEditor || plainEditor)) {
    return;
  }
  disposeEditors();
  if (!host.value || !originalModel || !modifiedModel) {
    return;
  }
  renderedAddedOnly = addedOnly;
  if (addedOnly) {
    plainEditor = monaco.editor.create(host.value, {
      ...editorOptions,
      model: modifiedModel,
      domReadOnly: true,
      ariaLabel: "新增内容预览",
    });
    return;
  }
  diffEditor = monaco.editor.createDiffEditor(host.value, {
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
  ensureEditor();
}

function createDiff() {
  destroyDiff();
  if (!host.value) {
    return;
  }
  const language = languageFor(props.path);
  originalModel = monaco.editor.createModel(props.original, language);
  modifiedModel = monaco.editor.createModel(props.modified, language);
  ensureEditor();
}

function syncMonacoTheme() {
  monaco.editor.setTheme(monacoThemeName());
}

onMounted(() => {
  createDiff();
  window.addEventListener("heron-theme-change", syncMonacoTheme);
});
watch(() => [props.path, props.original, props.modified, props.newFile], applyContent);
onBeforeUnmount(() => {
  window.removeEventListener("heron-theme-change", syncMonacoTheme);
  destroyDiff();
});
</script>

<template>
  <div ref="host" class="diff-viewer" />
</template>
