import { test } from "node:test";
import assert from "node:assert/strict";
import { environmentReason, runFailureCopy } from "../src/lib/experimentEnvironment.ts";
import type { ExperimentEnvironment, RunFailure } from "../src/lib/projectRun.ts";

function view(state: ExperimentEnvironment["state"], overrides: Partial<ExperimentEnvironment> = {}): ExperimentEnvironment {
  return {
    experimentId: "demo", runnerKind: "python", state,
    interpreter: { path: "C:/python.exe", source: "stored", version: "3.12.7", implementation: "CPython" },
    requiredDependencies: [], missingDependencies: [], minimumPython: "3.9", checkedAt: 1, fingerprint: "x", failure: null,
    ...overrides,
  };
}

test("environment copy covers states and dependency order", () => {
  assert.match(environmentReason(null), /尚未配置 Python/);
  assert.match(environmentReason(view("path_invalid")), /路径不可用/);
  assert.match(environmentReason(view("dependencies_missing", {
    requiredDependencies: [{ name: "matplotlib", present: false }, { name: "numpy", present: false }],
    missingDependencies: ["matplotlib", "numpy"],
  })), /matplotlib、numpy/);
  assert.match(environmentReason(view("version_unsupported")), /3\.9.*3\.12\.7/);
  assert.match(environmentReason(view("ready", { requiredDependencies: [{ name: "matplotlib", present: true }, { name: "numpy", present: true }] })), /matplotlib、numpy 已安装/);
  assert.equal(environmentReason(view("not_applicable")), "运行环境就绪 · 该项目使用可执行文件运行器。");
});

test("failure copy uses structured hint and bounded legacy first line", () => {
  const dependency: RunFailure = { code: "dependency_missing", message: "x", missingDependencies: ["pkg"], artifact: null, exitCode: 1, hint: "undeclared_dependency" };
  assert.match(runFailureCopy(dependency).title, /运行缺少 Python 模块 pkg/);
  assert.match(runFailureCopy(null).title, /运行失败/);
  assert.match(runFailureCopy({ ...dependency, code: "unknown", message: "Traceback line 2" }).title, /运行失败/);
});
