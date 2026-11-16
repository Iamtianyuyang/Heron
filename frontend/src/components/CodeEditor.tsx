import { useEffect, useRef } from "react";
import { defaultKeymap } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";
import { python } from "@codemirror/lang-python";
import {
  HighlightStyle,
  bracketMatching,
  syntaxHighlighting,
} from "@codemirror/language";
import { EditorState, type Extension } from "@codemirror/state";
import {
  EditorView,
  drawSelection,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";

interface CodeEditorProps {
  path: string;
  content: string;
  onActiveLine: (line: number) => void;
}

const highlightStyle = HighlightStyle.define([
  { tag: tags.comment, color: "#7c8b83", fontStyle: "italic" },
  { tag: [tags.keyword, tags.operatorKeyword], color: "#6f4b7e" },
  { tag: [tags.string, tags.special(tags.string)], color: "#8b5e34" },
  { tag: [tags.number, tags.bool, tags.null, tags.atom], color: "#9a6236" },
  {
    tag: [
      tags.function(tags.variableName),
      tags.definition(tags.function(tags.variableName)),
      tags.definition(tags.variableName),
      tags.className,
      tags.typeName,
    ],
    color: "#1f6b61",
  },
  { tag: tags.standard(tags.variableName), color: "#2f6570" },
  { tag: [tags.propertyName, tags.attributeName], color: "#255f7a" },
  { tag: [tags.meta, tags.annotation], color: "#7a6130" },
  { tag: tags.variableName, color: "#223840" },
  { tag: tags.heading, color: "var(--accent)", fontWeight: "600" },
  { tag: [tags.link, tags.url], color: "var(--accent)", textDecoration: "underline" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: tags.strong, fontWeight: "600" },
]);

const editorTheme = EditorView.theme({
  "&": {
    width: "100%",
    height: "100%",
    backgroundColor: "#ffffff",
    color: "#223840",
    fontSize: "12.5px",
  },
  "&.cm-focused": {
    outline: "none",
  },
  ".cm-scroller": {
    fontFamily: "var(--mono)",
    lineHeight: "22px",
    overflow: "auto",
  },
  ".cm-content": {
    padding: "10px 0 40px",
    caretColor: "var(--accent)",
    lineHeight: "22px",
  },
  ".cm-line": {
    padding: "0 24px 0 4px",
  },
  ".cm-gutters": {
    backgroundColor: "#ffffff",
    color: "#9aabb0",
    border: "none",
  },
  ".cm-lineNumbers .cm-gutterElement": {
    minWidth: "34px",
    padding: "0 14px 0 0",
    textAlign: "right",
  },
  ".cm-activeLine": {
    backgroundColor: "#eef5f9",
  },
  ".cm-activeLineGutter": {
    backgroundColor: "#eef5f9",
    color: "var(--accent)",
  },
  ".cm-selectionBackground": {
    backgroundColor: "#cfe3ef !important",
  },
  "&.cm-focused .cm-selectionBackground": {
    backgroundColor: "#cfe3ef !important",
  },
  ".cm-cursor, .cm-dropCursor": {
    borderLeftColor: "var(--accent)",
  },
  ".cm-matchingBracket": {
    backgroundColor: "#e3f0f7",
    outline: "1px solid var(--accent-line)",
  },
  ".cm-panels": {
    backgroundColor: "#f7fafb",
    color: "var(--ink)",
  },
});

function languageFor(path: string): Extension {
  const lower = path.toLowerCase();
  if (lower.endsWith(".py") || lower.endsWith(".pyi")) {
    return python();
  }
  if (lower.endsWith(".md") || lower.endsWith(".markdown")) {
    return markdown();
  }
  return [];
}

export default function CodeEditor({
  path,
  content,
  onActiveLine,
}: CodeEditorProps) {
  const host = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!host.current) {
      return;
    }
    const state = EditorState.create({
      doc: content,
      extensions: [
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightSpecialChars(),
        drawSelection(),
        bracketMatching(),
        highlightActiveLine(),
        languageFor(path),
        syntaxHighlighting(highlightStyle),
        keymap.of(defaultKeymap),
        EditorState.readOnly.of(true),
        EditorState.tabSize.of(4),
        EditorView.contentAttributes.of({
          "aria-label": `只读代码：${path}`,
          "aria-readonly": "true",
          "aria-multiline": "true",
          spellcheck: "false",
        }),
        editorTheme,
        EditorView.updateListener.of((update) => {
          if (!update.selectionSet && !update.focusChanged && !update.docChanged) {
            return;
          }
          const head = update.state.selection.main.head;
          onActiveLine(update.state.doc.lineAt(head).number);
        }),
      ],
    });
    const view = new EditorView({ state, parent: host.current });
    onActiveLine(1);
    return () => {
      view.destroy();
    };
  }, [path, content, onActiveLine]);

  return <div className="code-editor" ref={host} />;
}
