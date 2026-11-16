import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";

import { commands, type EnvCheck_Serialize, type SettingsView_Serialize } from "@/lib/bindings";
import { errorMessage } from "@/lib/errors";

type SettingsPanelProps = {
  moduleId: string | null;
  onClose: () => void;
};

export function SettingsPanel({ moduleId, onClose }: SettingsPanelProps) {
  const queryClient = useQueryClient();
  const [settings, setSettings] = useState<SettingsView_Serialize | null>(null);
  const [python, setPython] = useState("");
  const [agentProgram, setAgentProgram] = useState("");
  const [agentArgs, setAgentArgs] = useState("");
  const [check, setCheck] = useState<EnvCheck_Serialize | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void commands
      .getSettings()
      .then((view) => {
        setSettings(view);
        setPython(view.python ?? "");
        setAgentProgram(view.agent_program ?? "");
        setAgentArgs(view.agent_args.join("\n"));
      })
      .catch((reason: unknown) => setError(errorMessage(reason)));
  }, []);

  async function save() {
    setError(null);
    setMessage(null);
    try {
      const view = await commands.updateSettings(
        python.trim() ? python.trim() : null,
        agentProgram.trim() ? agentProgram.trim() : null,
        agentArgs
          .split("\n")
          .map((argument) => argument.trim())
          .filter(Boolean),
      );
      setSettings(view);
      setPython(view.python ?? "");
      setAgentProgram(view.agent_program ?? "");
      setAgentArgs(view.agent_args.join("\n"));
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      setMessage("已保存");
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  async function checkEnvironment() {
    if (!moduleId) return;
    setError(null);
    setMessage(null);
    try {
      setCheck(await commands.checkPythonEnv(moduleId));
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  return (
    <div className="settings">
      <div className="settings-head">
        <h2>设置</h2>
        <button type="button" className="secondary" onClick={onClose}>
          返回工作区
        </button>
      </div>
      <section>
        <p className="eyebrow">Python 解释器</p>
        <div className="settings-row">
          <input
            type="text"
            value={python}
            placeholder="C:\\path\\to\\python.exe"
            onChange={(event) => setPython(event.target.value)}
          />
          <button type="button" className="primary" onClick={() => void save()}>
            保存
          </button>
          <button type="button" className="secondary" disabled={!moduleId} onClick={() => void checkEnvironment()}>
            检测当前模块依赖
          </button>
        </div>
        <p className="muted">用于运行 Python 科研模块；平台不捆绑解释器。</p>
        {message && <p className="muted">{message}</p>}
        {error && <p role="alert" className="error">{error}</p>}
        {check && (
          <div className="env-check">
            <p>
              版本：{check.python_version ?? "未知"} · 解释器：{check.python}
            </p>
            <p>依赖：{check.dependencies.join("、") || "无声明"}</p>
            <p className={check.missing.length > 0 ? "error" : "muted"}>
              {check.missing.length > 0 ? `缺少：${check.missing.join("、")}` : "依赖检查通过"}
            </p>
          </div>
        )}
      </section>
      <section>
        <p className="eyebrow">Coding Agent</p>
        <div className="settings-row">
          <input
            type="text"
            value={agentProgram}
            placeholder="C:\\Program Files\\nodejs\\node.exe"
            onChange={(event) => setAgentProgram(event.target.value)}
          />
        </div>
        <textarea
          className="agent-args"
          value={agentArgs}
          placeholder={"CLI 入口与参数，每行一个；{prompt} 会被替换为提示词\nC:\\\\path\\\\to\\\\cli.js\n-p\n{prompt}"}
          onChange={(event) => setAgentArgs(event.target.value)}
        />
        <p className="muted">
          直接启动可执行文件，不经 shell。单次 CLI 使用这里的程序与参数模板；ACP 会话需要另配支持
          ACP 的适配器。npm 安装的 .cmd 不能直接运行，请指向 node.exe 与入口脚本。
        </p>
      </section>
      <section>
        <p className="eyebrow">环境</p>
        <p className="muted">版本 {settings?.version ?? "…"}</p>
        <p className="muted">数据目录：{settings?.data_dir ?? "…"}</p>
        <p className="muted">模块目录：{settings?.modules_root ?? "…"}</p>
      </section>
    </div>
  );
}
