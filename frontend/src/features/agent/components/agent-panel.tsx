import { useEffect, useState } from "react";
import { Channel } from "@tauri-apps/api/core";

import {
  commands,
  type AgentAcpView,
  type AgentChange,
  type AgentEvent,
  type AgentRunView,
} from "@/lib/bindings";
import { errorMessage } from "@/lib/errors";

type AgentPanelProps = {
  moduleId: string | null;
  initialPrompt: string;
  onClose: () => void;
};

type PermissionPrompt = {
  id: string;
  title: string;
  options: { id: string; name: string; kind: string }[];
};

export function AgentPanel({ moduleId, initialPrompt, onClose }: AgentPanelProps) {
  const [prompt, setPrompt] = useState(initialPrompt);
  useEffect(() => setPrompt(initialPrompt), [initialPrompt]);
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<AgentRunView | null>(null);
  const [acp, setAcp] = useState<AgentAcpView | null>(null);
  const [acpRunning, setAcpRunning] = useState(false);
  const [acpReady, setAcpReady] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [permission, setPermission] = useState<PermissionPrompt | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function run() {
    setError(null);
    setRunning(true);
    try {
      setResult(await commands.runAgent(moduleId, prompt));
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setRunning(false);
    }
  }

  async function runAcp() {
    setError(null);
    setAcp({ text: "", notices: [], stop_reason: null, changes: [] });
    setAcpRunning(true);
    const events = new Channel<AgentEvent>();
    events.onmessage = (event) => {
      if (event.kind === "started") {
        setAcpReady(true);
        return;
      }
      if (event.kind === "diff") {
        try {
          const change = JSON.parse(event.value) as AgentChange;
          setAcp((current) => current && ({
            ...current,
            changes: [...current.changes.filter((item) => item.path !== change.path), change],
          }));
        } catch {
          setError("无法解析 Agent 代码变更");
        }
        return;
      }
      if (event.kind === "permission") {
        try {
          setPermission(JSON.parse(event.value) as PermissionPrompt);
        } catch {
          setError("无法解析 Agent 权限请求");
        }
        return;
      }
      setAcp((current) => current && (event.kind === "text"
        ? { ...current, text: current.text + event.value }
        : { ...current, notices: [...current.notices, event.value] }));
    };
    try {
      const outcome = await commands.runAgentAcp(moduleId, prompt, events);
      events.onmessage = () => {};
      setAcp(outcome);
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      events.onmessage = () => {};
      setAcpReady(false);
      setCancelling(false);
      setPermission(null);
      setAcpRunning(false);
    }
  }

  async function decidePermission(optionId: string) {
    if (!permission) return;
    setError(null);
    try {
      await commands.respondAgentPermission(permission.id, optionId);
      setPermission(null);
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  async function cancelAcp() {
    setCancelling(true);
    try {
      await commands.cancelAgentAcp();
    } catch (reason) {
      setError(errorMessage(reason));
      setCancelling(false);
    }
  }

  return (
    <div className="agent">
      <div className="settings-head">
        <h2>Coding Agent</h2>
        <button type="button" className="secondary" onClick={onClose}>
          返回工作区
        </button>
      </div>
      <p className="muted">
        使用设置中配置的 Agent 程序在{moduleId ? "当前模块目录" : "数据目录"}运行一次任务。单次 CLI 与 ACP 会话需要对应的程序和参数；Agent 的工具权限取决于其配置。
      </p>
      <textarea
        className="agent-prompt"
        value={prompt}
        placeholder="例如：解释 numerics.py 中 laplacian_2d 的离散方式，并指出与 theory.md 的对应关系。"
        onChange={(event) => setPrompt(event.target.value)}
      />
      <div className="run-actions">
        <button
          type="button"
          className="primary"
          disabled={running || acpRunning || prompt.trim().length === 0}
          onClick={() => void run()}
        >
          {running ? "运行中…" : "单次 CLI"}
        </button>
        <button
          type="button"
          className="secondary"
          disabled={running || acpRunning || prompt.trim().length === 0}
          onClick={() => void runAcp()}
        >
          {acpRunning ? "ACP 会话中…" : "ACP 会话（需适配器）"}
        </button>
        {acpRunning && (
          <button type="button" className="secondary" disabled={!acpReady || cancelling} onClick={() => void cancelAcp()}>
            {cancelling ? "正在取消…" : "取消 ACP 会话"}
          </button>
        )}
        {result && (
          <span className="muted">
            退出码：{result.exit_code ?? "无"}
            {result.timed_out ? " · 超时" : ""}
          </span>
        )}
      </div>
      {error && <p role="alert" className="error">{error}</p>}
      {permission && (
        <section className="permission-card">
          <p className="eyebrow">Agent 请求权限</p>
          <p>{permission.title}</p>
          <div className="run-actions">
            {permission.options.map((option) => (
              <button
                key={option.id}
                type="button"
                className={option.kind.startsWith("allow") ? "primary" : "secondary"}
                onClick={() => void decidePermission(option.id)}
              >
                {option.name}
              </button>
            ))}
          </div>
        </section>
      )}
      {result && (
        <>
          {result.stdout && (
            <>
              <p className="eyebrow">输出</p>
              <pre className="agent-output">{result.stdout}</pre>
            </>
          )}
          {result.stderr && (
            <>
              <p className="eyebrow">错误输出</p>
              <pre className="agent-output error-output">{result.stderr}</pre>
            </>
          )}
        </>
      )}
      {acp && (
        <>
          <p className="eyebrow">ACP 回复{acp.stop_reason ? ` · ${acp.stop_reason}` : ""}</p>
          <pre className="agent-output">{acp.text || "（无文本输出）"}</pre>
          {acp.changes.length > 0 && (
            <>
              <p className="eyebrow">代码变更建议</p>
              {acp.changes.map((change) => (
                <details key={change.path} className="agent-change">
                  <summary>{change.path}</summary>
                  <pre className="agent-output">
                    {change.old_text ? `旧内容：\n${change.old_text}\n\n新内容：\n` : ""}
                    {change.new_text}
                  </pre>
                </details>
              ))}
            </>
          )}
          {acp.notices.length > 0 && (
            <>
              <p className="eyebrow">事件与权限</p>
              <ul>
                {acp.notices.map((notice, index) => (
                  <li key={`${notice}-${index}`}>{notice}</li>
                ))}
              </ul>
            </>
          )}
        </>
      )}
    </div>
  );
}
