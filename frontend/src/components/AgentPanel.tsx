import { useEffect, useRef, useState } from "react";
import { errorMessage } from "../lib/errors";
import { basename } from "../lib/files";
import type {
  AgentChange,
  Bridge,
  PermissionOption,
  PermissionRequest,
  ProjectInfo,
  Settings,
} from "../lib/types";
import {
  AgentIcon,
  AlertIcon,
  CloseIcon,
  SendIcon,
  StopIcon,
} from "./Icons";

interface AgentPanelProps {
  bridge: Bridge;
  settings: Settings | null;
  settingsError: string | null;
  project: ProjectInfo;
  activePath: string | null;
  activeLine: number;
  onOpenSettings: () => void;
}

interface ChatEntry {
  id: number;
  role: "user" | "agent";
  text: string;
  notices?: string[];
  changes?: AgentChange[];
}

function toPermission(value: string): PermissionRequest | null {
  try {
    const data = JSON.parse(value) as {
      id?: unknown;
      title?: unknown;
      options?: unknown;
    };
    if (typeof data.id !== "string") {
      return null;
    }
    const options: PermissionOption[] = Array.isArray(data.options)
      ? data.options.flatMap((option) => {
          if (
            option &&
            typeof option === "object" &&
            typeof (option as Record<string, unknown>).id === "string" &&
            typeof (option as Record<string, unknown>).name === "string"
          ) {
            const record = option as Record<string, unknown>;
            return [
              {
                optionId: record.id as string,
                name: record.name as string,
                kind: typeof record.kind === "string" ? record.kind : "",
              },
            ];
          }
          return [];
        })
      : [];
    return {
      id: data.id,
      title:
        typeof data.title === "string" ? data.title : "Agent 请求一项权限",
      options,
    };
  } catch {
    return null;
  }
}

function ChangeList({ changes }: { changes: AgentChange[] }) {
  if (changes.length === 0) {
    return null;
  }
  return (
    <section className="agent-changes">
      <p className="changes-title">提议修改 · 未应用</p>
      {changes.map((change, index) => (
        <details key={`${change.path}-${index}`} className="agent-change">
          <summary>{change.path}</summary>
          <pre>{change.newText}</pre>
          <p>
            Heron 尚未接入应用与提交流程；这段内容只作为 Agent
            的提议保留在会话里。
          </p>
        </details>
      ))}
    </section>
  );
}

export function AgentPanel({
  bridge,
  settings,
  settingsError,
  project,
  activePath,
  activeLine,
  onOpenSettings,
}: AgentPanelProps) {
  const [entries, setEntries] = useState<ChatEntry[]>([]);
  const [prompt, setPrompt] = useState("");
  const [running, setRunning] = useState(false);
  const [streaming, setStreaming] = useState("");
  const [permission, setPermission] = useState<PermissionRequest | null>(null);
  const [permissionBusy, setPermissionBusy] = useState(false);
  const [cancelRequested, setCancelRequested] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const idRef = useRef(1);
  const scrollRef = useRef<HTMLDivElement>(null);

  const configured = Boolean(settings?.agentProgram);

  useEffect(() => {
    setEntries([]);
    setPrompt("");
    setPermission(null);
    setError(null);
    setStreaming("");
    setRunning(false);
    return () => {
      void bridge.cancelAgent().catch(() => undefined);
    };
  }, [project.root, bridge]);

  useEffect(() => {
    const target = scrollRef.current;
    if (target) {
      target.scrollTop = target.scrollHeight;
    }
  }, [entries, streaming, permission, error]);

  const send = async () => {
    const text = prompt.trim();
    if (!text || running || !configured) {
      return;
    }
    const context = [
      `当前项目：${project.name}`,
      activePath ? `当前文件：${activePath}` : null,
      activePath ? `当前行：${activeLine}` : null,
    ]
      .filter(Boolean)
      .join("\n");
    const fullPrompt = `${context}\n\n${text}`;
    setEntries((current) => [
      ...current,
      { id: idRef.current++, role: "user", text },
    ]);
    setPrompt("");
    setRunning(true);
    setStreaming("");
    setPermission(null);
    setError(null);
    setCancelRequested(false);
    let accumulated = "";
    try {
      const result = await bridge.runProjectAgent(fullPrompt, (event) => {
        if (event.kind === "text") {
          accumulated += event.value;
          setStreaming(accumulated);
        } else if (event.kind === "permission") {
          const request = toPermission(event.value);
          if (request) {
            setPermission(request);
          } else {
            setError("Agent 发来了一个无法解析的权限请求。");
          }
        }
      });
      setEntries((current) => [
        ...current,
        {
          id: idRef.current++,
          role: "agent",
          text: result.text || accumulated || "Agent 结束了会话，但没有返回文本。",
          notices: result.notices,
          changes: result.changes,
        },
      ]);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setRunning(false);
      setStreaming("");
      setPermission(null);
    }
  };

  const stop = async () => {
    try {
      await bridge.cancelAgent();
      setCancelRequested(true);
    } catch (cause) {
      setError(errorMessage(cause));
    }
  };

  const respond = async (optionId: string) => {
    if (!permission) {
      return;
    }
    setPermissionBusy(true);
    try {
      await bridge.respondPermission(permission.id, optionId);
      setPermission(null);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPermissionBusy(false);
    }
  };

  return (
    <section className="agent-panel" aria-label="本地 Agent">
      <div className="panel-header agent-header">
        <span className="panel-title">Agent</span>
        <span
          className={`agent-chip${configured ? "" : " is-empty"}`}
          title={settings?.agentProgram ?? "尚未配置 ACP 适配器"}
        >
          {configured ? basename(settings?.agentProgram ?? "") : "未配置"}
        </span>
        <span className="agent-header-actions">
          {entries.length > 0 && !running ? (
            <button
              className="icon-button is-small"
              type="button"
              onClick={() => {
                setEntries([]);
                setError(null);
              }}
              title="清空会话"
              aria-label="清空会话"
            >
              <CloseIcon size={14} />
            </button>
          ) : null}
          {running ? (
            <button
              className="icon-button is-small"
              type="button"
              onClick={() => void stop()}
              title="停止 Agent"
              aria-label="停止 Agent"
            >
              <StopIcon size={14} />
            </button>
          ) : null}
        </span>
      </div>
      <div className="agent-scroll" ref={scrollRef} aria-live="polite">
        {entries.length === 0 && !running ? (
          <div className="agent-empty">
            <AgentIcon size={22} />
            {settings === null ? (
              settingsError ? (
                <>
                  <h2>无法读取 Agent 设置</h2>
                  <p>{settingsError}</p>
                  <button
                    className="secondary-button"
                    type="button"
                    onClick={onOpenSettings}
                  >
                    打开设置
                  </button>
                </>
              ) : (
                <p>正在读取 Agent 设置…</p>
              )
            ) : configured ? (
              <>
                <h2>向 Agent 询问当前文件</h2>
                <p>
                  Agent 在当前项目目录内运行，一次会话处理一轮请求。
                  Heron 只展示它的回复与提议修改，不自动应用。
                </p>
                <div className="suggestion-row">
                  <button
                    type="button"
                    className="suggestion-chip"
                    onClick={() =>
                      setPrompt("请解释当前文件的主要结构，并指出与理论文档相关的部分。")
                    }
                  >
                    解释当前文件
                  </button>
                  <button
                    type="button"
                    className="suggestion-chip"
                    onClick={() =>
                      setPrompt("阅读 theory/ 中的理论，指出它与当前实现可能不一致的地方。")
                    }
                  >
                    对照理论
                  </button>
                </div>
              </>
            ) : (
              <>
                <h2>本地 Agent 尚未配置</h2>
                <p>
                  配置一个 ACP 适配器程序后，Agent 会在当前项目目录内运行。
                  没有配置时，这个面板不会发送任何请求。
                </p>
                <button
                  className="secondary-button"
                  type="button"
                  onClick={onOpenSettings}
                >
                  配置 Agent
                </button>
              </>
            )}
          </div>
        ) : null}
        {entries.map((entry) =>
          entry.role === "user" ? (
            <div key={entry.id} className="message is-user">
              <p>{entry.text}</p>
            </div>
          ) : (
            <div key={entry.id} className="message is-agent">
              <span className="message-role">AGENT</span>
              <p className="message-text">{entry.text}</p>
              {entry.notices && entry.notices.length > 0 ? (
                <ul className="agent-notices">
                  {entry.notices.map((notice, index) => (
                    <li key={index}>{notice}</li>
                  ))}
                </ul>
              ) : null}
              {entry.changes ? <ChangeList changes={entry.changes} /> : null}
            </div>
          ),
        )}
        {running ? (
          <div className="message is-agent">
            <span className="message-role">AGENT</span>
            <p className="message-text">
              {streaming || (cancelRequested ? "正在停止…" : "正在读取项目并思考…")}
              <span className="stream-caret" aria-hidden="true" />
            </p>
          </div>
        ) : null}
        {permission ? (
          <div className="permission-card" role="alertdialog" aria-label="Agent 权限请求">
            <div className="permission-title">
              <AlertIcon size={15} />
              {permission.title}
            </div>
            <p>
              Agent 请求在你的项目目录内执行操作。选择一次响应；超时后请求会被拒绝。
            </p>
            <div className="permission-options">
              {permission.options.map((option) => (
                <button
                  key={option.optionId}
                  type="button"
                  className={
                    option.kind.startsWith("reject")
                      ? "secondary-button"
                      : "primary-button is-small"
                  }
                  disabled={permissionBusy}
                  onClick={() => void respond(option.optionId)}
                >
                  {option.name}
                </button>
              ))}
            </div>
          </div>
        ) : null}
        {error ? (
          <p className="agent-error" role="alert">
            <AlertIcon size={15} />
            {error}
          </p>
        ) : null}
      </div>
      <form
        className="agent-composer"
        onSubmit={(event) => {
          event.preventDefault();
          void send();
        }}
      >
        <div className="composer-context">
          {activePath ? (
            <span className="context-chip" title={activePath}>
              {basename(activePath)}
              <span>· L{activeLine}</span>
            </span>
          ) : (
            <span className="context-chip is-empty">未选择文件</span>
          )}
          <span className="composer-mode">项目目录 · 单轮 ACP</span>
        </div>
        <textarea
          value={prompt}
          onChange={(event) => setPrompt(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey) {
              event.preventDefault();
              void send();
            }
          }}
          rows={2}
          disabled={!configured || running}
          placeholder={
            configured
              ? "询问当前文件，或描述一次修改…"
              : "先在设置中配置本地 Agent"
          }
          aria-label="给 Agent 的消息"
        />
        <div className="composer-footer">
          <span className="composer-hint">Enter 发送 · Shift+Enter 换行</span>
          <button
            className="send-button"
            type="submit"
            disabled={!configured || running || !prompt.trim()}
            aria-label="发送消息"
            title="发送消息"
          >
            <SendIcon size={16} />
          </button>
        </div>
      </form>
    </section>
  );
}
