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

it("renders every state label and reason without an empty claim", async () => {
  const { environmentLabel, environmentReason } = await import("../../lib/experimentEnvironment");
  for (const state of ["not_configured", "path_invalid", "not_runnable", "version_unsupported", "dependencies_missing", "ready", "check_failed"] as const) {
    const wrapper = mount(ExperimentEnvironment, { props: props(state) });
    expect(wrapper.get(".exp-environment-chip").text()).toBe(environmentLabel(view(state)));
    expect(wrapper.get("#exp-environment-reason").text()).toBe(environmentReason(view(state)));
    wrapper.unmount();
  }
  expect(environmentReason(view("not_configured"))).not.toContain("已接入");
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
