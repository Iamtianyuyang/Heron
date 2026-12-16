import * as monaco from "monaco-editor/editor/editor.api";
import "monaco-editor/editor/contrib/contextmenu/browser/contextmenu";
import "monaco-editor/editor/contrib/clipboard/browser/clipboard";
import "monaco-editor/editor/contrib/find/browser/findController";
import "monaco-editor/editor/contrib/folding/browser/folding";
import "monaco-editor/editor/contrib/bracketMatching/browser/bracketMatching";
import "monaco-editor/editor/contrib/comment/browser/comment";
import "monaco-editor/editor/contrib/wordOperations/browser/wordOperations";
import "monaco-editor/editor/contrib/smartSelect/browser/smartSelect";
import "monaco-editor/editor/contrib/linesOperations/browser/linesOperations";
import "monaco-editor/editor/contrib/indentation/browser/indentation";
import "monaco-editor/languages/definitions/register.all";
import "monaco-editor/languages/features/json/register";
import JsonWorker from "monaco-editor/languages/features/json/json.worker?worker";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";

(self as unknown as { MonacoEnvironment: { getWorker: (_id: string, label: string) => Worker } }).MonacoEnvironment = {
  getWorker: (_id, label) => (label === "json" ? new JsonWorker() : new EditorWorker()),
};

monaco.editor.defineTheme("heron-workbench", {
  base: "vs",
  inherit: true,
  rules: [
    { token: "comment", foreground: "68768c", fontStyle: "italic" },
    { token: "string", foreground: "4e7a62" },
    { token: "keyword", foreground: "4858ac" },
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
    "editorLineNumber.foreground": "#7c8494",
    "editorLineNumber.activeForeground": "#5c626c",
    "editorGutter.background": "#fbfbfc",
    "editorWidget.background": "#ffffff",
    "editorWidget.border": "#e6e7eb",
    "diffEditor.insertedLineBackground": "#1682630d",
    "diffEditor.insertedTextBackground": "#16826324",
    "diffEditor.removedLineBackground": "#c04c5c0c",
    "diffEditor.removedTextBackground": "#c04c5c20",
    "diffEditor.diagonalFill": "#e0e5ec",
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
