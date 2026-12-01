<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { monaco } from "../lib/monaco";

const props = defineProps<{
  path: string;
  original: string;
  modified: string;
}>();

const host = ref<HTMLDivElement | null>(null);
let diffEditor: monaco.editor.IStandaloneDiffEditor | null = null;
let originalModel: monaco.editor.ITextModel | null = null;
let modifiedModel: monaco.editor.ITextModel | null = null;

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

function destroyDiff() {
  diffEditor?.dispose();
  originalModel?.dispose();
  modifiedModel?.dispose();
  diffEditor = null;
  originalModel = null;
  modifiedModel = null;
}

function applyContent() {
  const language = languageFor(props.path);
  if (!diffEditor || !originalModel || !modifiedModel) {
    return;
  }
  monaco.editor.setModelLanguage(originalModel, language);
  monaco.editor.setModelLanguage(modifiedModel, language);
  if (originalModel.getValue() !== props.original) {
    originalModel.setValue(props.original);
  }
  if (modifiedModel.getValue() !== props.modified) {
    modifiedModel.setValue(props.modified);
  }
}

function createDiff() {
  destroyDiff();
  if (!host.value) {
    return;
  }
  const language = languageFor(props.path);
  originalModel = monaco.editor.createModel(props.original, language);
  modifiedModel = monaco.editor.createModel(props.modified, language);
  diffEditor = monaco.editor.createDiffEditor(host.value, {
    theme: "heron-light",
    readOnly: true,
    originalEditable: false,
    renderSideBySide: false,
    automaticLayout: true,
    minimap: { enabled: false },
    lineNumbers: "on",
    folding: false,
    renderLineHighlight: "none",
    scrollBeyondLastLine: false,
    overviewRulerLanes: 0,
    hideCursorInOverviewRuler: true,
    renderOverviewRuler: false,
    useInlineViewWhenSpaceIsLimited: true,
    fontFamily:
      '"JetBrains Mono", Consolas, "SFMono-Regular", "Cascadia Mono", "Courier New", monospace',
    fontSize: 12.5,
    lineHeight: 20,
    padding: { top: 8, bottom: 12 },
    scrollbar: {
      verticalScrollbarSize: 8,
      horizontalScrollbarSize: 8,
    },
  });
  diffEditor.setModel({
    original: originalModel,
    modified: modifiedModel,
  });
}

onMounted(createDiff);
watch(() => [props.path, props.original, props.modified], applyContent);
onBeforeUnmount(destroyDiff);
</script>

<template>
  <div ref="host" class="diff-viewer" />
</template>
