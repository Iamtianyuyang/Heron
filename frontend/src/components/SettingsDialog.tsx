import { useEffect, useRef, useState } from "react";
import { errorMessage } from "../lib/errors";
import type { Settings } from "../lib/types";
import { AlertIcon, CloseIcon } from "./Icons";

interface SettingsDialogProps {
  open: boolean;
  settings: Settings | null;
  loadError: string | null;
  onClose: () => void;
  onReload: () => void;
  onSave: (input: {
    python: string;
    agentProgram: string;
    agentArgs: string[];
  }) => Promise<void>;
}

export function SettingsDialog({
  open,
  settings,
  loadError,
  onClose,
  onReload,
  onSave,
}: SettingsDialogProps) {
  const [python, setPython] = useState("");
  const [agentProgram, setAgentProgram] = useState("");
  const [agentArgs, setAgentArgs] = useState("");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const firstField = useRef<HTMLInputElement>(null);
  const dialogRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    setPython(settings?.python ?? "");
    setAgentProgram(settings?.agentProgram ?? "");
    setAgentArgs(settings?.agentArgs.join("\n") ?? "");
    setSaveError(null);
    const focus = window.setTimeout(() => firstField.current?.focus(), 0);
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onClose();
        return;
      }
      if (event.key !== "Tab" || !dialogRef.current) {
        return;
      }
      const focusable = Array.from(
        dialogRef.current.querySelectorAll<HTMLElement>(
          'button:not([disabled]), input:not([disabled]), textarea:not([disabled]), select:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])',
        ),
      );
      if (focusable.length === 0) {
        return;
      }
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.clearTimeout(focus);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open, settings, onClose]);

  if (!open) {
    return null;
  }

  const ready = settings !== null;

  return (
    <div
      className="dialog-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !saving) {
          onClose();
        }
      }}
    >
      <div
        className="settings-dialog"
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
      >
        <header className="dialog-header">
          <h2 id="settings-title">设置</h2>
          <button
            className="icon-button"
            type="button"
            onClick={onClose}
            aria-label="关闭设置"
            title="关闭"
          >
            <CloseIcon size={17} />
          </button>
        </header>
        {!ready ? (
          <div className="dialog-body">
            {loadError ? (
              <p className="inline-error" role="alert">
                <AlertIcon size={16} />
                {loadError}
                <button className="text-button" type="button" onClick={onReload}>
                  重试
                </button>
              </p>
            ) : (
              <p className="panel-loading">正在读取设置…</p>
            )}
          </div>
        ) : (
          <form
            onSubmit={(event) => {
              event.preventDefault();
              setSaving(true);
              setSaveError(null);
              void onSave({
                python,
                agentProgram,
                agentArgs: agentArgs
                  .split("\n")
                  .map((arg) => arg.trim())
                  .filter(Boolean),
              })
                .then(onClose)
                .catch((cause) => setSaveError(errorMessage(cause)))
                .finally(() => setSaving(false));
            }}
          >
            <div className="dialog-body">
              <section className="settings-section">
                <h3>本地 Agent</h3>
                <p className="settings-help">
                  Agent 通过 ACP 在打开的项目目录内运行。填写可执行文件路径；
                  参数每行一个。Heron 不替你应用 Agent 提议的修改。
                </p>
                <label className="settings-field">
                  <span>Agent 程序</span>
                  <input
                    ref={firstField}
                    value={agentProgram}
                    onChange={(event) => setAgentProgram(event.target.value)}
                    placeholder="ACP 适配器可执行文件路径"
                    spellCheck={false}
                  />
                </label>
                <label className="settings-field">
                  <span>Agent 参数</span>
                  <textarea
                    value={agentArgs}
                    onChange={(event) => setAgentArgs(event.target.value)}
                    rows={3}
                    placeholder="每行一个参数"
                    spellCheck={false}
                  />
                </label>
              </section>
              <section className="settings-section">
                <h3>Python 解释器</h3>
                <p className="settings-help">
                  用于插件运行时的 Python 解释器。项目实验入口尚未接入，
                  这里不会启动项目脚本。
                </p>
                <label className="settings-field">
                  <span>解释器路径</span>
                  <input
                    value={python}
                    onChange={(event) => setPython(event.target.value)}
                    placeholder="例如，Python 可执行文件路径"
                    spellCheck={false}
                  />
                </label>
              </section>
              <section className="settings-section">
                <h3>数据位置</h3>
                <dl className="settings-paths">
                  <div>
                    <dt>应用数据</dt>
                    <dd title={settings.dataDir}>{settings.dataDir}</dd>
                  </div>
                  <div>
                    <dt>插件目录</dt>
                    <dd title={settings.pluginsRoot}>{settings.pluginsRoot}</dd>
                  </div>
                </dl>
              </section>
              {saveError ? (
                <p className="inline-error" role="alert">
                  <AlertIcon size={16} />
                  {saveError}
                </p>
              ) : null}
            </div>
            <footer className="dialog-footer">
              <span className="dialog-version">Heron {settings.version}</span>
              <button
                className="secondary-button"
                type="button"
                onClick={onClose}
                disabled={saving}
              >
                取消
              </button>
              <button className="primary-button" type="submit" disabled={saving}>
                {saving ? "正在保存…" : "保存设置"}
              </button>
            </footer>
          </form>
        )}
      </div>
    </div>
  );
}
