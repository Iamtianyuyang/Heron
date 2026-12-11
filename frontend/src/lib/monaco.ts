import * as monaco from "monaco-editor/editor/editor.api";
import "monaco-editor/editor/contrib/contextmenu/browser/contextmenu";
import "monaco-editor/editor/contrib/clipboard/browser/clipboard";
import "monaco-editor/languages/definitions/python/register";
import "monaco-editor/languages/definitions/markdown/register";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";

(self as unknown as { MonacoEnvironment: { getWorker: () => Worker } }).MonacoEnvironment = {
  getWorker: () => new EditorWorker(),
};

monaco.editor.defineTheme("heron-workbench", {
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

export const MONACO_THEME = "heron-workbench";

monaco.editor.setTheme(MONACO_THEME);

export { monaco };
