import type { ExperimentEnvironment, RunFailure } from "./projectRun";

export const ENVIRONMENT_LABELS: Record<ExperimentEnvironment["state"], string> = {
  not_configured: "未配置",
  path_invalid: "路径无效",
  not_runnable: "无法运行",
  version_unsupported: "版本不满足",
  dependencies_missing: "依赖缺失",
  ready: "就绪",
  check_failed: "检查失败",
  not_applicable: "就绪",
};

export function environmentLabel(view: ExperimentEnvironment | null): string {
  return view ? ENVIRONMENT_LABELS[view.state] : "未配置";
}

export function environmentReason(view: ExperimentEnvironment | null): string {
  if (!view) return "尚未配置 Python。选择一个解释器并验证后即可运行实验。";
  const missing = view.missingDependencies.join("、");
  switch (view.state) {
    case "ready":
      return view.missingDependencies.length === 0 && view.requiredDependencies.length === 0
        ? `运行环境就绪${view.interpreter?.version ? ` · Python ${view.interpreter.version}` : ""}。`
        : `运行环境就绪${view.interpreter?.version ? ` · Python ${view.interpreter.version}` : ""} · ${view.requiredDependencies.map((item) => item.name).join("、")} 已安装。`;
    case "not_applicable":
      return "运行环境就绪 · 该项目使用可执行文件运行器。";
    case "not_configured":
      return "尚未配置 Python。选择一个解释器并验证后即可运行实验。";
    case "path_invalid":
      return "解释器路径不可用。请重新选择存在的 Python 可执行文件。";
    case "not_runnable":
      return view.failure?.hint === "windows_app_alias"
        ? "无法启动所选解释器。请检查路径或权限。（所选文件可能是 Microsoft Store 的 Python 别名；请关闭“应用执行别名”或选择真实安装的 python.exe。）"
        : "无法启动所选解释器。请检查路径或权限。";
    case "version_unsupported":
      return `Python 版本过低；需要 ${view.minimumPython} 或更高（当前 ${view.interpreter?.version ?? "未知"}）。`;
    case "dependencies_missing":
      return `缺少依赖：${missing}。请在所选环境中安装后重新检查。`;
    case "check_failed":
      const detail = (view.failure?.message ?? "内部错误").split(String.fromCharCode(10))[0].slice(0, 256);
      return `运行环境检查失败：${detail}。`;
  }
}

export function runFailureCopy(failure: RunFailure | null, declared: string[] = []): { title: string; detail: string } {
  if (!failure) return { title: "运行失败。", detail: "展开下方 stdout / stderr 查看详情。" };
  const names = failure.missingDependencies.join("、");
  switch (failure.code) {
    case "interpreter_unavailable": return { title: "未找到可用的 Python 解释器。", detail: "请在“运行环境”中选择并验证解释器。" };
    case "interpreter_spawn_failed": return { title: "无法启动 Python 解释器。", detail: "请检查路径、权限或 Windows 应用执行别名。" };
    case "dependency_missing": {
      const name = failure.missingDependencies[0] ?? "";
      return failure.hint === "undeclared_dependency"
        ? { title: `运行缺少 Python 模块 ${name}。`, detail: "如果它是第三方依赖，请在实验清单中声明。" }
        : { title: `缺少 Python 依赖：${names}。`, detail: "请在运行环境中安装后点击“重新检查”。" };
    }
    case "runner_exit_nonzero": return { title: `运行器异常退出（退出码 ${failure.exitCode ?? "未知"}）。`, detail: "展开下方 stdout / stderr 查看详情。" };
    case "result_missing": return { title: "运行器没有生成 result.json。", detail: "请检查运行器输出与退出码。" };
    case "result_invalid": return { title: "result.json 无法解析。", detail: "请检查运行器输出与结果文件。" };
    case "artifact_missing": return { title: `缺少声明产物：${failure.artifact ?? ""}。`, detail: "请检查运行器输出与产物路径。" };
    case "timed_out": return { title: "运行超时。", detail: "请缩短实验参数或检查运行器。" };
    case "validation_failed": return { title: "结果验证未通过。", detail: "请查看指标与日志。" };
    case "cleanup_unconfirmed": return { title: "进程清理未确认，项目保持锁定。", detail: "请关闭相关进程后重试。" };
    default: return { title: "运行失败。", detail: "展开下方 stdout / stderr 查看详情。" };
  }
  void declared;
}
