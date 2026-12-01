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
    { token: "comment", foreground: "7c8b83", fontStyle: "italic" },
    { token: "string", foreground: "8b5e34" },
    { token: "keyword", foreground: "6f4b7e" },
    { token: "number", foreground: "9a6236" },
    { token: "type.identifier", foreground: "1f6b61" },
    { token: "identifier", foreground: "223840" },
    { token: "delimiter", foreground: "52656b" },
    { token: "operator", foreground: "52656b" },
    { token: "tag", foreground: "6f4b7e" },
    { token: "attribute.name", foreground: "255f7a" },
    { token: "attribute.value", foreground: "8b5e34" },
  ],
  colors: {
    "editor.background": "#ffffff",
    "editor.foreground": "#223840",
    "editor.lineHighlightBackground": "#eef5f9",
    "editor.selectionBackground": "#cfe3ef",
    "editor.inactiveSelectionBackground": "#e6f1f6",
    "editorCursor.foreground": "#08466d",
    "editorLineNumber.foreground": "#9aabb0",
    "editorLineNumber.activeForeground": "#08466d",
    "editorGutter.background": "#ffffff",
    "editorWidget.background": "#ffffff",
    "editorWidget.border": "#e3ebec",
    "editorIndentGuide.background1": "#eef2f3",
    "editorIndentGuide.activeBackground1": "#d5e1e4",
    "scrollbarSlider.background": "#c3d1d455",
    "scrollbarSlider.hoverBackground": "#aebfc480",
    "scrollbarSlider.activeBackground": "#8fa4aa80",
  },
});

monaco.editor.setTheme("heron-light");

export { monaco };
