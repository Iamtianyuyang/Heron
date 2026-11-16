import { useEffect, useRef } from "react";

import * as monaco from "monaco-editor";

type SourceViewProps = {
  path: string;
  content: string;
  startLine: number | null;
  endLine: number | null;
};

export function SourceView({ path, content, startLine, endLine }: SourceViewProps) {
  const container = useRef<HTMLDivElement>(null);
  const editor = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const decoration = useRef<monaco.editor.IEditorDecorationsCollection | null>(null);

  useEffect(() => {
    if (!container.current) return;
    monaco.editor.defineTheme("heron-marginalia", {
      base: "vs",
      inherit: true,
      rules: [
        { token: "comment", foreground: "7A838C", fontStyle: "italic" },
        { token: "keyword", foreground: "B8342A" },
        { token: "string", foreground: "395C8C" },
        { token: "number", foreground: "395C8C" },
      ],
      colors: {
        "editor.background": "#FCFBF8",
        "editor.foreground": "#2A3036",
        "editor.lineHighlightBackground": "#F1F3F6",
        "editorLineNumber.foreground": "#9AA1A9",
        "editor.selectionBackground": "#D8E3F1",
      },
    });
    const instance = monaco.editor.create(container.current, {
      value: content,
      language: "python",
      readOnly: true,
      theme: "heron-marginalia",
      minimap: { enabled: false },
      fontSize: 13,
      lineHeight: 21,
      scrollBeyondLastLine: false,
      automaticLayout: true,
      renderLineHighlight: "none",
      overviewRulerLanes: 0,
      padding: { top: 12, bottom: 12 },
    });
    editor.current = instance;
    return () => {
      decoration.current?.clear();
      instance.dispose();
      editor.current = null;
    };
  }, [content]);

  useEffect(() => {
    const instance = editor.current;
    if (!instance) return;
    decoration.current?.clear();
    if (startLine === null || endLine === null) return;
    decoration.current = instance.createDecorationsCollection([
      {
        range: new monaco.Range(startLine, 1, endLine, 1),
        options: { isWholeLine: true, className: "symbol-highlight" },
      },
    ]);
    instance.revealLinesInCenter(startLine, endLine);
  }, [startLine, endLine, path]);

  return <div className="editor" ref={container} aria-label="源码" />;
}
