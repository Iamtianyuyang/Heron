import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useQuery } from "@tanstack/react-query";

import { errorMessage } from "@/lib/errors";

import { TheoryView } from "@/features/code-reader/components/theory-view";
import { ExperimentPanel } from "@/features/experiments/components/experiment-panel";
import { AgentPanel } from "@/features/agent/components/agent-panel";
import { PaperPanel } from "@/features/paper-case/components/paper-panel";
import { SettingsPanel } from "@/features/settings/components/settings-panel";
import {
  commands,
  type ModuleDetail_Serialize,
  type ModuleList,
  type SymbolSummary_Serialize,
} from "@/lib/bindings";

type Tab = "source" | "theory" | "experiment";

const SourceView = lazy(() =>
  import("@/features/code-reader/components/source-view").then((module) => ({
    default: module.SourceView,
  })),
);

function agentName(program: string | null | undefined, args: string[]): string {
  if (!program) return "未配置 Agent";
  const joined = [program, ...args].join(" ").toLowerCase();
  if (joined.includes("codex")) return "Codex";
  if (joined.includes("pi-coding-agent")) return "Pi";
  return program.split(/[\\/]/).pop() ?? "本机 Agent";
}

export default function App() {
  const modulesQuery = useQuery({
    queryKey: ["modules"],
    queryFn: () => commands.listModules(),
  });
  const settingsQuery = useQuery({
    queryKey: ["settings"],
    queryFn: () => commands.getSettings(),
  });
  const modules: ModuleList | null = modulesQuery.data ?? null;
  const [activeModuleId, setActiveModuleId] = useState<string | null>(null);
  const [detail, setDetail] = useState<ModuleDetail_Serialize | null>(null);
  const [symbols, setSymbols] = useState<SymbolSummary_Serialize[] | null>(null);
  const [activeSymbolId, setActiveSymbolId] = useState<string | null>(null);
  const [files, setFiles] = useState<Record<string, string>>({});
  const [tab, setTab] = useState<Tab>("source");
  const [error, setError] = useState<string | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const [showPaper, setShowPaper] = useState(false);
  const [closeBlocked, setCloseBlocked] = useState(false);
  const [showAgent, setShowAgent] = useState(false);
  const [ask, setAsk] = useState("");
  const [agentSeed, setAgentSeed] = useState("");

  useEffect(() => {
    const unsubscribe = listen("close-blocked", () => setCloseBlocked(true));
    return () => {
      void unsubscribe.then((stop) => stop());
    };
  }, []);

  useEffect(() => {
    if (modules && !activeModuleId) {
      setActiveModuleId(modules.modules[0]?.id ?? null);
    }
  }, [modules, activeModuleId]);

  useEffect(() => {
    if (modulesQuery.error) {
      setError(String(modulesQuery.error));
    }
  }, [modulesQuery.error]);

  useEffect(() => {
    if (!activeModuleId) return;
    setSymbols(null);
    setDetail(null);
    setFiles({});
    void Promise.all([
      commands.getModule(activeModuleId),
      commands.getModuleSymbols(activeModuleId),
    ])
      .then(([module, indexed]) => {
        setDetail(module);
        setSymbols(indexed);
        setActiveSymbolId(indexed[0]?.stable_id ?? null);
      })
      .catch((reason: unknown) => setError(errorMessage(reason)));
  }, [activeModuleId]);

  const activeSymbol = useMemo(
    () => symbols?.find((symbol) => symbol.stable_id === activeSymbolId) ?? null,
    [symbols, activeSymbolId],
  );

  useEffect(() => {
    if (!activeModuleId || !activeSymbol) return;
    const path = activeSymbol.relative_path;
    if (files[path] !== undefined) return;
    void commands
      .readModuleSource(activeModuleId, path, null, null)
      .then((file) => setFiles((current) => ({ ...current, [path]: file.content })))
      .catch((reason: unknown) => setError(errorMessage(reason)));
  }, [activeModuleId, activeSymbol, files]);

  async function openSource(path: string) {
    if (!activeModuleId || files[path] !== undefined) {
      setTab("source");
      return;
    }
    try {
      const file = await commands.readModuleSource(activeModuleId, path, null, null);
      setFiles((current) => ({ ...current, [path]: file.content }));
      setTab("source");
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  function openTheory(reference: string) {
    setTab("theory");
    const anchor = reference.split("#")[1];
    if (anchor) {
      requestAnimationFrame(() => {
        document.getElementById(anchor)?.scrollIntoView({ block: "start" });
      });
    }
  }

  const currentFile = activeSymbol ? files[activeSymbol.relative_path] : undefined;
  const linkedTheory = activeSymbol?.theory.filter((link) => link.status === "linked").length ?? 0;
  const linkedValidation =
    activeSymbol?.validation.filter((link) => link.status === "linked").length ?? 0;
  const agent = agentName(
    settingsQuery.data?.agent_program,
    settingsQuery.data?.agent_args ?? [],
  );
  const agentReady = Boolean(settingsQuery.data?.agent_program);

  function openAgent(text: string) {
    const context = activeSymbol
      ? `当前函数：${activeSymbol.relative_path}:${activeSymbol.start_line}-${activeSymbol.end_line}（${activeSymbol.qualified_name}）\n`
      : "";
    setAgentSeed(`${context}${text}`.trim());
    setAsk("");
    setShowSettings(false);
    setShowPaper(false);
    setShowAgent(true);
  }

  function submitAsk() {
    if (!agentReady) {
      setShowPaper(false);
      setShowAgent(false);
      setShowSettings(true);
      return;
    }
    openAgent(ask);
  }

  return (
    <div className="app">
      <header className="topbar">
        <div className="identity">
          <span className="brand">HERON</span>
          {detail && (
            <span className="module-meta">
              {detail.summary.name} <i>/</i> {detail.summary.version}
            </span>
          )}
        </div>
        <form
          className="agent-ask"
          onSubmit={(event) => {
            event.preventDefault();
            submitAsk();
          }}
        >
          <button
            type="button"
            className="agent-who"
            title={agentReady ? "打开 Agent 会话" : "配置本机 Agent"}
            onClick={() => (agentReady ? openAgent("") : setShowSettings(true))}
          >
            <span className={agentReady ? "agent-dot ready" : "agent-dot"} />
            {agent}
            {agentReady && <small>· 本机</small>}
          </button>
          <input
            aria-label="询问本机 Coding Agent"
            value={ask}
            placeholder={
              agentReady
                ? "询问当前函数、理论或运行证据…"
                : "配置本机 Agent 后可直接在上下文中提问"
            }
            onChange={(event) => setAsk(event.target.value)}
          />
          <button type="submit" className="ask-submit" disabled={!agentReady || ask.trim() === ""}>
            提问
          </button>
        </form>
        <nav className="top-actions" aria-label="工具">
          <button
            type="button"
            className={showPaper ? "top-action active" : "top-action"}
            aria-pressed={showPaper}
            onClick={() => {
              setShowSettings(false);
              setShowAgent(false);
              setShowPaper((value) => !value);
            }}
          >
            论文案例
          </button>
          <button
            type="button"
            className={showSettings ? "top-action active" : "top-action"}
            aria-pressed={showSettings}
            onClick={() => {
              setShowPaper(false);
              setShowAgent(false);
              setShowSettings((value) => !value);
            }}
          >
            设置
          </button>
        </nav>
      </header>
      {error && (
        <p role="alert" className="error-banner">
          {error}
        </p>
      )}
      {closeBlocked && (
        <div className="overlay" role="dialog" aria-modal="true" aria-label="关闭确认">
          <div className="overlay-card">
            <h2>实验仍在运行</h2>
            <p className="muted">直接退出会取消当前实验，已完成的运行记录仍会保留。</p>
            <div className="run-actions">
              <button type="button" className="secondary" onClick={() => setCloseBlocked(false)}>
                继续等待
              </button>
              <button
                type="button"
                className="primary"
                onClick={() => void commands.confirmClose(true)}
              >
                取消实验并退出
              </button>
            </div>
          </div>
        </div>
      )}
      <div className="panel-slot" hidden={!showAgent}>
        <AgentPanel
          moduleId={detail?.summary.id ?? null}
          initialPrompt={agentSeed}
          onClose={() => setShowAgent(false)}
        />
      </div>
      {showSettings ? (
        <SettingsPanel moduleId={detail?.summary.id ?? null} onClose={() => setShowSettings(false)} />
      ) : showPaper ? (
        <PaperPanel onClose={() => setShowPaper(false)} />
      ) : showAgent ? null : !modules ? (
        <p className="status">正在读取模块…</p>
      ) : (
        <div className="workspace">
          <aside className="column modules">
            <p className="nav-label">模块</p>
            {modules.modules.map((module) => (
              <button
                key={module.id}
                type="button"
                className={module.id === activeModuleId ? "item active" : "item"}
                onClick={() => setActiveModuleId(module.id)}
              >
                <span>{module.name}</span>
                <small>{module.version}</small>
              </button>
            ))}
            {modules.errors.map((failure) => (
              <p key={failure.path} className="error">
                {failure.path}: {failure.message}
              </p>
            ))}
            <p className="nav-label">函数</p>
            {symbols?.map((symbol) => (
              <button
                key={symbol.stable_id}
                type="button"
                className={symbol.stable_id === activeSymbolId ? "item symbol active" : "item symbol"}
                onClick={() => {
                  setActiveSymbolId(symbol.stable_id);
                  setTab("source");
                }}
              >
                <span>{symbol.qualified_name}</span>
                <small>
                  {symbol.start_line}–{symbol.end_line}
                </small>
              </button>
            ))}
            {activeSymbol && (
              <>
                <p className="nav-label">证据</p>
                <dl className="index-stats">
                  <div>
                    <dt>理论</dt>
                    <dd>{activeSymbol.theory.filter((link) => link.status === "linked").length}</dd>
                  </div>
                  <div>
                    <dt>测试</dt>
                    <dd>{activeSymbol.validation.filter((link) => link.status === "linked").length}</dd>
                  </div>
                </dl>
              </>
            )}
            {detail && (
              <p className="index-foot">
                {detail.summary.revision_kind === "git" ? "commit" : "内容哈希"}{" "}
                {detail.summary.revision.slice(0, 8)}
                {detail.summary.dirty && " · 有未提交改动"}
              </p>
            )}
          </aside>

          <main className="column reader">
            <div className="reader-head">
              <h1>
                {tab === "experiment"
                  ? detail?.summary.name ?? "实验"
                  : activeSymbol?.qualified_name ?? detail?.summary.name ?? "正在读取模块"}
              </h1>
              <p className="reader-sub">
                {tab === "experiment"
                  ? detail
                    ? `实验参数 · ${detail.parameters.length} 项 · 运行记录与验证分开呈现`
                    : "实验运行与验证"
                  : activeSymbol
                    ? `${activeSymbol.relative_path} · 第 ${activeSymbol.start_line}–${activeSymbol.end_line} 行`
                    : detail
                      ? `${detail.parameters.length} 个参数 · ${detail.assumptions.length} 条模块假设`
                      : "索引符号与证据关系"}
              </p>
            </div>
            <div className="tabs" role="tablist">
              <button
                type="button"
                role="tab"
                aria-selected={tab === "source"}
                className={tab === "source" ? "tab active" : "tab"}
                onClick={() => setTab("source")}
              >
                源码
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={tab === "theory"}
                className={tab === "theory" ? "tab active" : "tab"}
                onClick={() => setTab("theory")}
              >
                理论
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={tab === "experiment"}
                className={tab === "experiment" ? "tab active" : "tab"}
                onClick={() => setTab("experiment")}
              >
                实验
              </button>
              <span className="reader-mode">只读源码 · 证据联动</span>
            </div>
            {tab === "experiment" && detail ? (
              <ExperimentPanel moduleId={detail.summary.id} parameters={detail.parameters} />
            ) : tab === "source" ? (
              currentFile !== undefined && activeSymbol ? (
                <Suspense fallback={<p className="status">正在加载编辑器…</p>}>
                  <SourceView
                    path={activeSymbol.relative_path}
                    content={currentFile}
                    startLine={activeSymbol.start_line}
                    endLine={activeSymbol.end_line}
                  />
                </Suspense>
              ) : (
                <p className="status">正在读取源码…</p>
              )
            ) : detail ? (
              <TheoryView markdown={detail.theory} />
            ) : (
              <p className="status">正在读取理论文档…</p>
            )}
          </main>

          <aside className="column inspector">
            <div className="margin-head">
              <h2>页边证据</h2>
              {activeSymbol && <span>与第 {activeSymbol.start_line}–{activeSymbol.end_line} 行关联</span>}
            </div>
            {!activeSymbol ? (
              <p className="muted">选择一个函数，查看它对应的理论与测试。</p>
            ) : (
              <>
                <article className="margin-note">
                  <div className="note-sign pencil">理论引用 · {linkedTheory} 条已关联</div>
                  {activeSymbol.theory.length === 0 && <p className="note-empty">未关联理论章节</p>}
                  {activeSymbol.theory.map((link) => (
                    <button
                      key={link.reference}
                      type="button"
                      className={link.status === "linked" ? "note-link" : "note-link unlinked"}
                      disabled={link.status !== "linked"}
                      onClick={() => openTheory(link.reference)}
                    >
                      <span>{link.reference}</span>
                      <small>{link.status === "linked" ? "在理论中打开" : link.reason ?? "未关联"}</small>
                    </button>
                  ))}
                </article>
                <article className="margin-note rubric">
                  <div className="note-sign rubric">验证证据 · {linkedValidation} 条已关联</div>
                  {activeSymbol.validation.length === 0 && <p className="note-empty">未关联测试</p>}
                  {activeSymbol.validation.map((link) => (
                    <button
                      key={link.reference}
                      type="button"
                      className={link.status === "linked" ? "note-link" : "note-link unlinked"}
                      disabled={link.status !== "linked"}
                      onClick={() => void openSource(link.reference.split("::")[0])}
                    >
                      <span>{link.reference}</span>
                      <small>{link.status === "linked" ? "打开测试源码" : link.reason ?? "未关联"}</small>
                    </button>
                  ))}
                </article>
                {detail && (
                  <article className="margin-note">
                    <div className="note-sign">模块假设</div>
                    <ul className="assumption-list">
                      {detail.assumptions.map((item) => (
                        <li key={item}>{item}</li>
                      ))}
                    </ul>
                    {detail.missing_paths.length > 0 && (
                      <p className="error">缺失文件：{detail.missing_paths.join("、")}</p>
                    )}
                  </article>
                )}
                <article className="agent-note">
                  <div className="note-sign rubric">Agent · {agent}</div>
                  <p>
                    当前函数附带 {linkedTheory} 条理论与 {linkedValidation} 条测试。提问会携带函数位置，
                    在模块目录启动本地会话。
                  </p>
                  <button
                    type="button"
                    className="note-action"
                    onClick={() => openAgent("请解释这个函数与页边证据的关系。")}
                  >
                    在 Agent 中提问
                  </button>
                </article>
              </>
            )}
          </aside>
        </div>
      )}
    </div>
  );
}
