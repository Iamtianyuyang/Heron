<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { CodeSelection } from "../lib/types";
import { monaco } from "../lib/monaco";

const props = defineProps<{
  path: string;
  content: string;
}>();

const emit = defineEmits<{
  line: [line: number];
  selection: [selection: CodeSelection];
}>();

const host = ref<HTMLDivElement | null>(null);
let editor: monaco.editor.IStandaloneCodeEditor | null = null;
let model: monaco.editor.ITextModel | null = null;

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

function destroyEditor() {
  editor?.dispose();
  model?.dispose();
  editor = null;
  model = null;
}

function emitSelection() {
  if (!editor || !model) {
    return;
  }
  const selection = editor.getSelection();
  if (!selection) {
    return;
  }
  emit("line", selection.positionLineNumber);
  emit("selection", {
    startLine: selection.startLineNumber,
    endLine: selection.endLineNumber,
    text: model.getValueInRange(selection),
  });
}

function createEditor() {
  destroyEditor();
  if (!host.value) {
    return;
  }
  model = monaco.editor.createModel(props.content, languageFor(props.path));
  editor = monaco.editor.create(host.value, {
    model,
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
  emit("line", 1);
  emit("selection", { startLine: 1, endLine: 1, text: "" });
}

onMounted(createEditor);
watch(() => [props.path, props.content], createEditor);
onBeforeUnmount(destroyEditor);
</script>

<template>
  <div ref="host" class="code-editor" />
</template>
