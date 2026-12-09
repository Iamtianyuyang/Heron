import * as monaco from "monaco-editor/editor/editor.api";
import "monaco-editor/editor/contrib/contextmenu/browser/contextmenu";
import "monaco-editor/editor/contrib/clipboard/browser/clipboard";
import "monaco-editor/languages/definitions/python/register";
import "monaco-editor/languages/definitions/markdown/register";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";

(self as unknown as { MonacoEnvironment: { getWorker: () => Worker } }).MonacoEnvironment = {
  getWorker: () => new EditorWorker(),
};

monaco.editor.defineTheme("heron-light", {
  base: "vs",
  inherit: true,
  rules: [
    { token: "comment", foreground: "8a9199", fontStyle: "italic" },
    { token: "string", foreground: "8a5a2b" },
    { token: "keyword", foreground: "6d4d86" },
    { token: "number", foreground: "9a6236" },
    { token: "type.identifier", foreground: "2f6b62" },
    { token: "identifier", foreground: "24272d" },
    { token: "delimiter", foreground: "5f666f" },
    { token: "operator", foreground: "5f666f" },
    { token: "tag", foreground: "6d4d86" },
    { token: "attribute.name", foreground: "255f7a" },
    { token: "attribute.value", foreground: "8a5a2b" },
  ],
  colors: {
    "editor.background": "#ffffff",
    "editor.foreground": "#24272d",
    "editor.lineHighlightBackground": "#f7f8f9",
    "editor.lineHighlightBorder": "#00000000",
    "editor.selectionBackground": "#dbe8f1",
    "editor.inactiveSelectionBackground": "#edf2f6",
    "editorCursor.foreground": "#08466d",
    "editorLineNumber.foreground": "#b0b5bd",
    "editorLineNumber.activeForeground": "#5f666f",
    "editorGutter.background": "#ffffff",
    "editorWidget.background": "#ffffff",
    "editorWidget.border": "#e5e7eb",
    "editorIndentGuide.background1": "#f1f2f3",
    "editorIndentGuide.activeBackground1": "#dfe3e7",
    "scrollbarSlider.background": "#c9ced4",
    "scrollbarSlider.hoverBackground": "#b4bac2",
    "scrollbarSlider.activeBackground": "#9aa1aa",
  },
});

monaco.editor.setTheme("heron-light");

export { monaco };
