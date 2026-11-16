import { lazy, Suspense, useEffect } from "react";
import { basename } from "../lib/files";
import type { ProjectFile, ProjectInfo } from "../lib/types";
import { AlertIcon, CloseIcon } from "./Icons";

const CodeEditor = lazy(() => import("./CodeEditor"));

interface EditorAreaProps {
  project: ProjectInfo;
  openFiles: string[];
  selectedPath: string | null;
  file: ProjectFile | null;
  loading: boolean;
  error: string | null;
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
        <li>点击或拖选代码定位光标；↑ ↓ / PageUp / PageDown 移动，状态栏显示当前行。</li>
        <li>代码为只读，可选择并复制文本。</li>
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
  onActiveLine,
  onSelectTab,
  onCloseTab,
  onRetry,
}: EditorAreaProps) {
  useEffect(() => {
    onActiveLine(1);
  }, [file?.path, selectedPath, onActiveLine]);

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
          <Suspense
            fallback={<div className="editor-loading">正在加载代码视图…</div>}
          >
            <CodeEditor
              path={file.path}
              content={file.content}
              onActiveLine={onActiveLine}
            />
          </Suspense>
        ) : null}
      </div>
    </section>
  );
}
