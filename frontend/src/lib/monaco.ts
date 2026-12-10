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

monaco.editor.defineTheme("heron-paper", {
  base: "vs",
  inherit: true,
  rules: [
    { token: "comment", foreground: "a09a8d", fontStyle: "italic" },
    { token: "string", foreground: "5f7350" },
    { token: "keyword", foreground: "35506e" },
    { token: "number", foreground: "8a6a2f" },
    { token: "type.identifier", foreground: "4e6a62" },
    { token: "identifier", foreground: "2a2823" },
    { token: "delimiter", foreground: "6b6659" },
    { token: "operator", foreground: "6b6659" },
    { token: "tag", foreground: "35506e" },
    { token: "attribute.name", foreground: "4e6a62" },
    { token: "attribute.value", foreground: "5f7350" },
  ],
  colors: {
    "editor.background": "#fbfaf7",
    "editor.foreground": "#2a2823",
    "editor.lineHighlightBackground": "#f5f2ea",
    "editor.lineHighlightBorder": "#00000000",
    "editor.selectionBackground": "#ead9d1",
    "editor.inactiveSelectionBackground": "#f1e8e3",
    "editorCursor.foreground": "#a6452f",
    "editorLineNumber.foreground": "#b6ae9f",
    "editorLineNumber.activeForeground": "#6b6659",
    "editorGutter.background": "#fbfaf7",
    "editorWidget.background": "#ffffff",
    "editorWidget.border": "#e8e4da",
    "editorIndentGuide.background1": "#efebe2",
    "editorIndentGuide.activeBackground1": "#dcd6c9",
    "scrollbarSlider.background": "#d3cec180",
    "scrollbarSlider.hoverBackground": "#c4bdae",
    "scrollbarSlider.activeBackground": "#b3ab9a",
  },
});

monaco.editor.defineTheme("heron-console", {
  base: "vs",
  inherit: true,
  rules: [
    { token: "comment", foreground: "9aa0aa", fontStyle: "italic" },
    { token: "string", foreground: "4e7a62" },
    { token: "keyword", foreground: "3157d5" },
    { token: "number", foreground: "8a6a2f" },
    { token: "type.identifier", foreground: "3f6e78" },
    { token: "identifier", foreground: "1b1e24" },
    { token: "delimiter", foreground: "5c626c" },
    { token: "operator", foreground: "5c626c" },
    { token: "tag", foreground: "3157d5" },
    { token: "attribute.name", foreground: "3f6e78" },
    { token: "attribute.value", foreground: "4e7a62" },
  ],
  colors: {
    "editor.background": "#fbfbfc",
    "editor.foreground": "#1b1e24",
    "editor.lineHighlightBackground": "#f2f4f8",
    "editor.lineHighlightBorder": "#00000000",
    "editor.selectionBackground": "#dce4fa",
    "editor.inactiveSelectionBackground": "#e9eefb",
    "editorCursor.foreground": "#3157d5",
    "editorLineNumber.foreground": "#a8adb6",
    "editorLineNumber.activeForeground": "#5c626c",
    "editorGutter.background": "#fbfbfc",
    "editorWidget.background": "#ffffff",
    "editorWidget.border": "#e6e7eb",
    "editorIndentGuide.background1": "#eef0f3",
    "editorIndentGuide.activeBackground1": "#d9dce2",
    "scrollbarSlider.background": "#c9ced480",
    "scrollbarSlider.hoverBackground": "#b4bac2",
    "scrollbarSlider.activeBackground": "#9aa1aa",
  },
});

export function monacoThemeName(): "heron-paper" | "heron-console" {
  return document.documentElement.dataset.theme === "console"
    ? "heron-console"
    : "heron-paper";
}

export function applyMonacoTheme() {
  monaco.editor.setTheme(monacoThemeName());
}

monaco.editor.setTheme("heron-paper");

export { monaco };
