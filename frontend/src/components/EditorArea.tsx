import {
  useEffect,
  useMemo,
  useRef,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { basename } from "../lib/files";
import { highlightLines } from "../lib/highlight";
import type { ProjectFile, ProjectInfo } from "../lib/types";
import { AlertIcon, CloseIcon } from "./Icons";

interface EditorAreaProps {
  project: ProjectInfo;
  openFiles: string[];
  selectedPath: string | null;
  file: ProjectFile | null;
  loading: boolean;
  error: string | null;
  activeLine: number;
  onActiveLine: (line: number) => void;
  onSelectTab: (path: string) => void;
  onCloseTab: (path: string) => void;
  onRetry: () => void;
}

function Welcome({ project }: { project: ProjectInfo }) {
  return (
    <div className="editor-welcome">
      <h2>从项目文件开始阅读</h2>
      <p>
        {project.name} 的真实文件列在左侧；选中文本文件后，这里按行显示内容。
        当前版本不写入文件。
      </p>
      <ul className="welcome-list">
        <li>点击行号或使用 ↑ ↓ 移动当前行；状态栏显示行位置。</li>
        <li>右侧渲染 theory/ 中的 Markdown 与 LaTeX 公式。</li>
        <li>Agent 在项目目录内运行，并把提议的修改留在会话里。</li>
      </ul>
      <p className="welcome-note">
        代码关联、项目实验运行与 PDF 阅读尚未接入。
      </p>
    </div>
  );
}

export function EditorArea({
  project,
  openFiles,
  selectedPath,
  file,
  loading,
  error,
  activeLine,
  onActiveLine,
  onSelectTab,
  onCloseTab,
  onRetry,
}: EditorAreaProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const lines = useMemo(
    () => (file ? file.content.split("\n") : []),
    [file],
  );
  const tokens = useMemo(
    () => (file ? highlightLines(file.path, file.content) : []),
    [file],
  );

  useEffect(() => {
    onActiveLine(1);
    scrollRef.current?.scrollTo({ top: 0, left: 0 });
  }, [file?.path, selectedPath, onActiveLine]);

  const moveTo = (line: number) => {
    const next = Math.min(Math.max(1, line), Math.max(1, lines.length));
    onActiveLine(next);
    scrollRef.current
      ?.querySelector(`[data-line="${next}"]`)
      ?.scrollIntoView({ block: "nearest" });
  };

  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (!file) {
      return;
    }
    const jumps: Record<string, number> = {
      ArrowDown: activeLine + 1,
      ArrowUp: activeLine - 1,
      PageDown: activeLine + 20,
      PageUp: activeLine - 20,
      Home: 1,
      End: lines.length,
    };
    const next = jumps[event.key];
    if (next === undefined) {
      return;
    }
    event.preventDefault();
    moveTo(next);
  };

  const path = file?.path ?? selectedPath;
  const segments = path?.split("/") ?? [];

  return (
    <section className="editor" aria-label="代码阅读">
      {openFiles.length > 0 ? (
        <div className="editor-tabs" role="tablist" aria-label="打开的文件">
          {openFiles.map((openPath) => (
            <div
              key={openPath}
              className={`editor-tab${openPath === selectedPath ? " is-active" : ""}`}
            >
              <button
                className="tab-label"
                type="button"
                role="tab"
                aria-selected={openPath === selectedPath}
                onClick={() => onSelectTab(openPath)}
                title={openPath}
              >
                <span className="tab-dot" aria-hidden="true" />
                <span className="tab-name">{basename(openPath)}</span>
              </button>
              <button
                className="tab-close"
                type="button"
                onClick={() => onCloseTab(openPath)}
                aria-label={`关闭 ${basename(openPath)}`}
                title="关闭"
              >
                <CloseIcon size={12} />
              </button>
            </div>
          ))}
        </div>
      ) : null}
      {path ? (
        <div className="editor-breadcrumb" title={path}>
          <span>{project.name}</span>
          {segments.map((segment, index) => (
            <span key={`${segment}-${index}`} className="crumb-part">
              <span className="crumb-sep">/</span>
              {index === segments.length - 1 ? (
                <b>{segment}</b>
              ) : (
                <span>{segment}</span>
              )}
            </span>
          ))}
        </div>
      ) : null}
      <div className="editor-body">
        {!path ? (
          <Welcome project={project} />
        ) : loading ? (
          <div className="editor-loading" aria-live="polite">
            正在读取 {basename(path)}…
          </div>
        ) : error ? (
          <div className="editor-empty" role="alert">
            <AlertIcon size={18} />
            <h2>无法预览这个文件</h2>
            <p>{error}</p>
            <button className="secondary-button" type="button" onClick={onRetry}>
              重新读取
            </button>
          </div>
        ) : file ? (
          <div
            className="code-scroll"
            ref={scrollRef}
            tabIndex={0}
            role="group"
            aria-label={`只读代码：${file.path}`}
            onKeyDown={onKeyDown}
          >
            <div className="code-block">
              {lines.map((_line, index) => {
                const lineNumber = index + 1;
                return (
                  <div
                    key={lineNumber}
                    data-line={lineNumber}
                    className={`code-line${lineNumber === activeLine ? " is-active" : ""}`}
                    onClick={() => {
                      onActiveLine(lineNumber);
                      scrollRef.current?.focus();
                    }}
                  >
                    <span className="line-number" aria-hidden="true">
                      {lineNumber}
                    </span>
                    <span className="line-source">
                      {tokens[index]?.length ? (
                        tokens[index].map((token, tokenIndex) => (
                          <span
                            key={tokenIndex}
                            className={token.className}
                          >
                            {token.text}
                          </span>
                        ))
                      ) : (
                        <span> </span>
                      )}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        ) : null}
      </div>
    </section>
  );
}
