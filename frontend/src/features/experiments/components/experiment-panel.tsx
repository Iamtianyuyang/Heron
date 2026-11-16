import { useCallback, useEffect, useState } from "react";
import { Channel } from "@tauri-apps/api/core";

import {
  commands,
  type ArtifactView,
  type EventView,
  type MetricView,
  type ParameterView_Serialize,
  type ParamValue,
  type RunView_Serialize,
} from "@/lib/bindings";
import { errorMessage } from "@/lib/errors";

type FormValue = string | boolean;

type ExperimentPanelProps = {
  moduleId: string;
  parameters: ParameterView_Serialize[];
};

function initialValues(parameters: ParameterView_Serialize[]): Record<string, FormValue> {
  return Object.fromEntries(
    parameters.map((parameter) => [
      parameter.name,
      parameter.kind === "boolean"
        ? parameter.default === "true"
        : parameter.default ?? "",
    ]),
  );
}

export function ExperimentPanel({ moduleId, parameters }: ExperimentPanelProps) {
  const [values, setValues] = useState<Record<string, FormValue>>(() =>
    initialValues(parameters),
  );
  const [fileLabels, setFileLabels] = useState<Record<string, string>>({});
  const [run, setRun] = useState<RunView_Serialize | null>(null);
  const [events, setEvents] = useState<EventView[]>([]);
  const [cursor, setCursor] = useState(0);
  const [metrics, setMetrics] = useState<MetricView[]>([]);
  const [artifacts, setArtifacts] = useState<ArtifactView[]>([]);
  const [logs, setLogs] = useState("");
  const [preview, setPreview] = useState<string | null>(null);
  const [exported, setExported] = useState<string | null>(null);
  const [history, setHistory] = useState<RunView_Serialize[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const refreshHistory = useCallback(async () => {
    try {
      setHistory(await commands.listRuns(moduleId));
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }, [moduleId]);

  useEffect(() => {
    setValues(initialValues(parameters));
    setFileLabels({});
    setRun(null);
    setEvents([]);
    setCursor(0);
    setMetrics([]);
    setArtifacts([]);
    setPreview(null);
    setLogs("");
    void refreshHistory();
  }, [moduleId, parameters, refreshHistory]);

  async function loadDetails(runId: string) {
    const [nextMetrics, nextArtifacts, stderr, stdout] = await Promise.all([
      commands.getRunMetrics(runId),
      commands.listRunArtifacts(runId),
      commands.readRunLog(runId, "stderr").catch(() => ""),
      commands.readRunLog(runId, "stdout").catch(() => ""),
    ]);
    setMetrics(nextMetrics);
    setArtifacts(nextArtifacts);
    setLogs([stdout.trim(), stderr.trim()].filter(Boolean).join("\n"));
    const previewArtifact = nextArtifacts.find((artifact) => artifact.name === "preview");
    if (previewArtifact) {
      try {
        setPreview(await commands.readArtifact(runId, previewArtifact.name));
      } catch {
        setPreview(null);
      }
    }
  }

  useEffect(() => {
    if (!run || !["queued", "running"].includes(run.status)) return;
    const timer = setTimeout(async () => {
      try {
        const next = await commands.getRun(run.id);
        setRun(next);
        if (!["queued", "running"].includes(next.status)) {
          const residual = await commands.getRunEvents(run.id, cursor);
          if (residual.length > 0) {
            setEvents((current) => [...current, ...residual]);
          }
          await loadDetails(run.id);
          await refreshHistory();
        }
      } catch (reason) {
        setError(errorMessage(reason));
      }
    }, 800);
    return () => clearTimeout(timer);
  }, [run, cursor, refreshHistory]);

  async function startRun() {
    setError(null);
    setBusy(true);
    try {
      const payload: Record<string, ParamValue> = {};
      for (const parameter of parameters) {
        const value = values[parameter.name];
        if (parameter.kind === "boolean") {
          payload[parameter.name] = Boolean(value);
        } else if (parameter.kind === "integer" || parameter.kind === "number") {
          const number = Number(value);
          if (!Number.isFinite(number)) {
            throw new Error(`${parameter.name} 需要有效数字`);
          }
          payload[parameter.name] = number;
        } else if (parameter.kind === "file") {
          if (String(value).length > 0) {
            payload[parameter.name] = String(value);
          }
        } else {
          payload[parameter.name] = String(value);
        }
      }
      const channel = new Channel<EventView>();
      channel.onmessage = (event) => {
        setEvents((current) => {
          if (current.some((existing) => existing.seq === event.seq)) return current;
          return [...current, event];
        });
        setCursor((current) => Math.max(current, event.seq));
      };
      const started = await commands.startRun(moduleId, payload, channel);
      setRun(started);
      setEvents([]);
      setCursor(0);
      setMetrics([]);
      setArtifacts([]);
      setPreview(null);
      setLogs("");
      await refreshHistory();
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setBusy(false);
    }
  }

  async function pickFile(name: string) {
    setError(null);
    try {
      const selection = await commands.selectRunInput(moduleId, name);
      if (!selection) return;
      setValues((current) => ({ ...current, [name]: selection.value }));
      setFileLabels((current) => ({
        ...current,
        [name]: `${selection.file_name} · ${Math.max(1, Math.round((selection.size ?? 0) / 1024))} KB · ${selection.sha256.slice(0, 12)}…`,
      }));
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  async function openRun(item: RunView_Serialize) {
    setRun(item);
    setEvents([]);
    setCursor(0);
    setPreview(null);
    try {
      const historyEvents = await commands.getRunEvents(item.id, 0);
      setEvents(historyEvents);
      setCursor(historyEvents.at(-1)?.seq ?? 0);
      await loadDetails(item.id);
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  const active = run && ["queued", "running"].includes(run.status);

  return (
    <div className="experiment">
      <section>
        <p className="eyebrow">参数</p>
        <div className="form-grid">
          {parameters.map((parameter) => (
            <label key={parameter.name} className="field">
              <span>
                {parameter.name}
                {parameter.required && <small> · 必填</small>}
                {parameter.unit && <small> · {parameter.unit}</small>}
              </span>
              {parameter.kind === "file" ? (
                <span className="file-input">
                  <span className="muted">
                    {fileLabels[parameter.name] ?? "未选择文件"}
                  </span>
                  <button type="button" className="secondary" onClick={() => void pickFile(parameter.name)}>
                    选择文件
                  </button>
                  {values[parameter.name] !== "" && (
                    <button
                      type="button"
                      className="secondary"
                      onClick={() => {
                        setValues((current) => ({ ...current, [parameter.name]: "" }));
                        setFileLabels((current) => ({ ...current, [parameter.name]: "" }));
                      }}
                    >
                      清除
                    </button>
                  )}
                </span>
              ) : parameter.kind === "boolean" ? (
                <input
                  type="checkbox"
                  checked={Boolean(values[parameter.name])}
                  onChange={(event) =>
                    setValues((current) => ({
                      ...current,
                      [parameter.name]: event.target.checked,
                    }))
                  }
                />
              ) : parameter.kind === "enum" ? (
                <select
                  value={String(values[parameter.name] ?? "")}
                  onChange={(event) =>
                    setValues((current) => ({
                      ...current,
                      [parameter.name]: event.target.value,
                    }))
                  }
                >
                  {parameter.options.map((option) => (
                    <option key={option} value={option}>
                      {option}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  type={parameter.kind === "string" ? "text" : "number"}
                  step="any"
                  min={parameter.minimum ?? undefined}
                  max={parameter.maximum ?? undefined}
                  value={String(values[parameter.name] ?? "")}
                  onChange={(event) =>
                    setValues((current) => ({
                      ...current,
                      [parameter.name]: event.target.value,
                    }))
                  }
                />
              )}
            </label>
          ))}
        </div>
        <div className="run-actions">
          <button type="button" className="primary" disabled={busy || Boolean(active)} onClick={() => void startRun()}>
            运行实验
          </button>
          {active && (
            <button
              type="button"
              className="secondary"
              onClick={() => void commands.cancelRun(run.id).catch((reason: unknown) => setError(errorMessage(reason)))}
            >
              取消
            </button>
          )}
          {run && (
            <span className="muted">
              执行：{run.status} · 验证：{run.validation_status}
            </span>
          )}
        </div>
        {error && <p role="alert" className="error">{error}</p>}
      </section>

      {run && (
        <section className="run-result">
          <p className="eyebrow">本次运行</p>
          <p className="muted">
            {run.id} · {run.revision_kind === "git" ? run.revision.slice(0, 8) : run.revision.slice(0, 12)}
            {run.dirty && " · 工作区有改动"}
          </p>
          {events.length > 0 && (
            <p className="muted">
              进度：{Math.round((events.at(-1)?.progress ?? 0) * 100)}%
            </p>
          )}
          {run.error && <p role="alert" className="error">{run.error}</p>}
          {preview && <img className="preview" src={preview} alt="波场预览" />}
          {metrics.length > 0 && (
            <dl className="metrics">
              {metrics.map((metric) => (
                <div key={metric.name}>
                  <dt>{metric.name}</dt>
                  <dd>{metric.value}</dd>
                </div>
              ))}
            </dl>
          )}
          {artifacts.length > 0 && (
            <ul className="artifact-list">
              {artifacts.map((artifact) => (
                <li key={artifact.name} className="artifact-row">
                  <span>
                    {artifact.name} · {artifact.path} · {Math.round((artifact.size ?? 0) / 1024)} KB
                  </span>
                  <button
                    type="button"
                    className="secondary"
                    onClick={() =>
                      void commands
                        .exportArtifact(run.id, artifact.name)
                        .then((path) => setExported(path))
                        .catch((reason: unknown) => setError(errorMessage(reason)))
                    }
                  >
                    另存
                  </button>
                </li>
              ))}
            </ul>
          )}
          {exported && <p className="muted">已导出：{exported}</p>}
          {logs && <pre className="logs">{logs}</pre>}
        </section>
      )}

      <section>
        <p className="eyebrow">历史实验</p>
        {history.length === 0 && <p className="muted">还没有运行记录</p>}
        {history.map((item) => (
          <button key={item.id} type="button" className="history-item" onClick={() => void openRun(item)}>
            <span>{item.id}</span>
            <small>
              {item.status} · {item.validation_status}
            </small>
          </button>
        ))}
      </section>
    </div>
  );
}
