import { Suspense, lazy, useMemo } from "react";
import { basename } from "../lib/files";
import type { ProjectTree } from "../lib/types";
import { AlertIcon, BookIcon, LinkIcon } from "./Icons";

const Markdown = lazy(() => import("./Markdown"));

interface TheoryPanelProps {
  tree: ProjectTree | null;
  theoryPath: string | null;
  content: string | null;
  loading: boolean;
  error: string | null;
  onSelect: (path: string) => void;
  onRetry: () => void;
}

export function TheoryPanel({
  tree,
  theoryPath,
  content,
  loading,
  error,
  onSelect,
  onRetry,
}: TheoryPanelProps) {
  const theoryFiles = useMemo(
    () =>
      (tree?.entries ?? [])
        .filter(
          (entry) =>
            entry.kind === "file" &&
            entry.path.startsWith("theory/") &&
            entry.path.toLowerCase().endsWith(".md"),
        )
        .map((entry) => entry.path),
    [tree],
  );

  return (
    <aside className="theory-panel" aria-label="理论文档">
      <div className="panel-header">
        <span className="panel-title">理论</span>
        <span className="panel-count">{theoryFiles.length}</span>
      </div>
      {theoryFiles.length === 0 ? (
        <div className="panel-empty">
          <BookIcon size={20} />
          <h2>这个项目还没有理论文档</h2>
          <p>
            在 theory/ 下放入 Markdown 文件后，这里会显示可阅读的正文与公式。
            理论到代码的关联尚未接入。
          </p>
        </div>
      ) : (
        <>
          <div className="theory-tabs" role="tablist" aria-label="理论文件">
            {theoryFiles.map((path) => (
              <button
                key={path}
                type="button"
                role="tab"
                aria-selected={path === theoryPath}
                className={`theory-tab${path === theoryPath ? " is-active" : ""}`}
                onClick={() => onSelect(path)}
                title={path}
              >
                {basename(path)}
              </button>
            ))}
          </div>
          <div className="theory-scroll">
            {loading ? (
              <p className="panel-loading" aria-live="polite">
                正在读取理论文档…
              </p>
            ) : error ? (
              <div className="panel-empty" role="alert">
                <AlertIcon size={18} />
                <h2>无法读取理论文档</h2>
                <p>{error}</p>
                <button
                  className="secondary-button"
                  type="button"
                  onClick={onRetry}
                >
                  重新读取
                </button>
              </div>
            ) : content ? (
              <>
                <Suspense
                  fallback={<p className="panel-loading">正在排版公式…</p>}
                >
                  <Markdown source={content} />
                </Suspense>
                <section className="association-gap" aria-label="代码关联状态">
                  <div className="association-title">
                    <LinkIcon size={14} />
                    代码关联尚未记录
                  </div>
                  <p>
                    Heron 还没有把这段理论绑定到代码选区。当前版本并列展示两份真实文件，
                    不生成模拟关联或验证状态。
                  </p>
                </section>
              </>
            ) : (
              <p className="panel-loading">理论文档为空。</p>
            )}
          </div>
        </>
      )}
    </aside>
  );
}
