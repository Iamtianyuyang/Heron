import { useEffect, useState } from "react";

import {
  commands,
  type CodeRefView,
  type PaperSymbol,
  type PaperView,
} from "@/lib/bindings";
import { errorMessage } from "@/lib/errors";

type PaperPanelProps = { onClose: () => void };

type Snippet = {
  path: string;
  start: number;
  end: number;
  content: string;
};

export function PaperPanel({ onClose }: PaperPanelProps) {
  const [paper, setPaper] = useState<PaperView | null>(null);
  const [snippet, setSnippet] = useState<Snippet | null>(null);
  const [pageText, setPageText] = useState<{ page: number; text: string } | null>(null);
  const [symbols, setSymbols] = useState<PaperSymbol[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void commands
      .getPaperCase()
      .then(setPaper)
      .catch((reason: unknown) => setError(errorMessage(reason)));
    void commands
      .getPaperSymbols()
      .then(setSymbols)
      .catch(() => setSymbols([]));
  }, []);

  async function openRange(path: string, start: number, end: number) {
    setError(null);
    try {
      const source = await commands.readPaperSource(path, start, end);
      setSnippet({ path, start, end, content: source.content });
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  function openSnippet(reference: CodeRefView) {
    return openRange(reference.path, reference.start_line, reference.end_line);
  }

  async function openPage(page: number) {
    setError(null);
    try {
      setPageText(await commands.readPaperPage(page));
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  const lines = snippet ? snippet.content.split("\n") : [];

  return (
    <div className="paper">
      <div className="settings-head">
        <h2>论文案例</h2>
        <button type="button" className="secondary" onClick={onClose}>
          返回工作区
        </button>
      </div>
      {error && <p role="alert" className="error">{error}</p>}
      {!paper ? (
        <p className="muted">正在读取论文证据…</p>
      ) : (
        <>
          <p className="paper-title">{paper.title}</p>
          <p className="muted">
            DOI {paper.doi} · commit {paper.commit.slice(0, 8)}
            {paper.dirty ? " · 工作区有改动" : ""} · 论文 SHA-256 {paper.sha256.slice(0, 12)}…
          </p>
          {paper.links.map((link, index) => (
            <section key={`${link.pdf_page}-${index}`} className="paper-link">
              <p className="muted">
                PDF 第 {link.pdf_page} 页 · 印刷页 {link.printed_page} · {link.section} · 状态：
                {link.status}
              </p>
              <blockquote>{link.quote}</blockquote>
              <p className="muted">{link.reason}</p>
              <p className="muted">{link.limitations}</p>
              <button type="button" className="secondary" onClick={() => void openPage(link.pdf_page)}>
                查看论文第 {link.pdf_page} 页
              </button>
              <div className="paper-code">
                {link.code.map((reference) => (
                  <button
                    key={`${reference.path}-${reference.start_line}`}
                    type="button"
                    className="link"
                    disabled={!reference.exists}
                    onClick={() => void openSnippet(reference)}
                  >
                    <span>
                      {reference.path}:{reference.start_line}–{reference.end_line}
                    </span>
                    <small>
                      {reference.symbol}
                      {reference.exists ? "" : " · 未找到或行号无效"}
                    </small>
                  </button>
                ))}
              </div>
            </section>
          ))}
          {pageText && (
            <section>
              <p className="eyebrow">论文正文 · 第 {pageText.page} 页</p>
              <pre className="paper-page">{pageText.text}</pre>
            </section>
          )}
          {symbols.length > 0 && (
            <section>
              <p className="eyebrow">源码符号索引 · {symbols.length} 项</p>
              <div className="symbol-index">
                {symbols.map((symbol) => (
                  <button
                    key={`${symbol.path}-${symbol.name}-${symbol.start_line}`}
                    type="button"
                    className="history-item"
                    onClick={() => void openRange(symbol.path, symbol.start_line, symbol.end_line)}
                  >
                    <span>{symbol.name}</span>
                    <small>
                      {symbol.path}:{symbol.start_line}
                    </small>
                  </button>
                ))}
              </div>
            </section>
          )}
          {snippet && (
            <section>
              <p className="eyebrow">
                源码片段 · {snippet.path}:{snippet.start}–{snippet.end}
              </p>
              <pre className="paper-source">
                {lines.map((line, index) => (
                  <span key={index} className="code-line">
                    <i>{snippet.start + index}</i>
                    {line}
                    {"\n"}
                  </span>
                ))}
              </pre>
            </section>
          )}
        </>
      )}
    </div>
  );
}
