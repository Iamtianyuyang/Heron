import { mount } from "@vue/test-utils";
import { expect, it } from "vitest";
import ExperimentEnvironment from "../ExperimentEnvironment.vue";
import type { ExperimentEnvironment as View } from "../../lib/projectRun";

const view = (state: View["state"]): View => ({
  experimentId: "demo", runnerKind: "python", state,
  interpreter: state === "not_configured" ? null : { path: "C:/long/python.exe", source: "stored", version: "3.12.7", implementation: "CPython" },
  requiredDependencies: [], missingDependencies: [], minimumPython: "3.9", checkedAt: 1, fingerprint: "x", failure: null,
});
const props = (state: View["state"]) => ({
  view: view(state), candidate: null, phase: "checked" as const, dirty: false, error: null,
  check: async () => {}, configure: async () => {}, markDraft: () => {}, pick: async () => null,
});

it("renders the reason and described controls", () => {
  const wrapper = mount(ExperimentEnvironment, { props: props("not_configured") });
  const input = wrapper.get('input[aria-label="Python 解释器路径"]');
  expect(input.attributes("aria-describedby")).toBe("exp-environment-reason");
  expect(wrapper.get("#exp-environment-reason").isVisible()).toBe(true);
  expect(wrapper.findAll("button").map((item) => item.text())).toContain("验证并保存");
});

it("not_applicable renders no interactive controls", () => {
  const wrapper = mount(ExperimentEnvironment, { props: props("not_applicable") });
  expect(wrapper.findAll("button")).toHaveLength(0);
  expect(wrapper.find("input").exists()).toBe(false);
});

it("renders the exact design copy for every state", () => {
  const table: Array<[View["state"], string, string]> = [
    ["not_configured", "未配置", "尚未配置 Python。选择一个解释器并验证后即可运行实验。"],
    ["path_invalid", "路径无效", "解释器路径不可用。请重新选择存在的 Python 可执行文件。"],
    ["not_runnable", "无法运行", "无法启动所选解释器。请检查路径或权限。"],
    ["version_unsupported", "版本不满足", "Python 版本过低；需要 3.9 或更高（当前 3.12.7）。"],
    ["dependencies_missing", "依赖缺失", "缺少依赖：matplotlib、numpy。请在所选环境中安装后重新检查。"],
    ["ready", "就绪", "运行环境就绪 · Python 3.12.7。"],
    ["check_failed", "检查失败", "运行环境检查失败：内部错误。"],
    ["not_applicable", "就绪", "运行环境就绪 · 该项目使用可执行文件运行器。"],
  ];
  for (const [state, label, reason] of table) {
    const value = state === "dependencies_missing"
      ? { ...view(state), requiredDependencies: [{ name: "matplotlib", present: false }, { name: "numpy", present: false }], missingDependencies: ["matplotlib", "numpy"] }
      : view(state);
    const wrapper = mount(ExperimentEnvironment, { props: { ...props(state), view: value } });
    expect(wrapper.get(".exp-environment-chip").text()).toBe(label);
    expect(wrapper.get("#exp-environment-reason").text()).toBe(reason);
    wrapper.unmount();
  }
});

it("checking disables every action and shows the checking reason", () => {
  const wrapper = mount(ExperimentEnvironment, { props: { ...props("ready"), phase: "checking" } });
  expect(wrapper.get("#exp-environment-reason").text()).toContain("正在检查");
  for (const button of wrapper.findAll("button")) expect(button.attributes("disabled")).toBeDefined();
});

it("keeps a long path in the input title and routes pick, check and save", async () => {
  const long = `C:/${"very-long-segment/".repeat(20)}python.exe`;
  const calls: string[] = [];
  const pick = async () => { calls.push("pick"); return "C:/picked.exe"; };
  const check = async () => { calls.push("check"); };
  const configure = async (value: string) => { calls.push(`configure:${value}`); };
  const markDraft = (value: string) => calls.push(`draft:${value}`);
  const wrapper = mount(ExperimentEnvironment, { props: { ...props("ready"), view: { ...view("ready"), interpreter: { ...view("ready").interpreter!, path: long } }, pick, check, configure, markDraft } });
  expect(wrapper.get("input").attributes("title")).toBe(long);
  await wrapper.get('input[aria-label="Python 解释器路径"]').setValue("C:/typed.exe");
  expect(calls).toContain("draft:C:/typed.exe");
  await wrapper.findAll("button").find((b) => b.text() === "验证并保存")!.trigger("click");
  expect(calls).toContain("configure:C:/typed.exe");
  await wrapper.findAll("button").find((b) => b.text() === "重新检查")!.trigger("click");
  expect(calls).toContain("check");
  await wrapper.findAll("button").find((b) => b.text() === "选择解释器…")!.trigger("click");
  await Promise.resolve(); await Promise.resolve();
  expect(calls).toContain("pick");
  expect(calls).toContain("draft:C:/picked.exe");
});
