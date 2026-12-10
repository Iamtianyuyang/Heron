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
