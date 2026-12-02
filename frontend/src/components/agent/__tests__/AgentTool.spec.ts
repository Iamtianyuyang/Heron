import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import AgentTool from "../AgentTool.vue";
import type { AgentToolBlock } from "../../../composables/agentTranscript";
import type { AgentChange } from "../../../lib/types";

function block(changes: AgentChange[]): AgentToolBlock {
  return { type: "tool", name: "Edit", status: "changed", decision: null, events: 1, notes: [], input: null, output: null, error: null, changes };
}
const change = (path: string, applied = false): AgentChange => ({ path, oldText: "old\n", newText: "new\n", applied });
const mountTool = (changes: AgentChange[], applyChange?: (item: AgentChange) => Promise<{ path: string; created: boolean }>) =>
  mount(AgentTool, { props: { block: block(changes), applyChange }, global: { stubs: { DiffViewer: true } } });

it("keeps an existing empty file distinct from a new file", () => {
  const DiffStub = { props: ["path", "original", "modified", "newFile"], template: '<div class="diff-stub" :data-new="String(newFile)" :data-original="original" />' };
  const wrapper = mount(AgentTool, { props: { block: block([{ path: "src/empty.py", oldText: "", newText: "new", applied: false }]) }, global: { stubs: { DiffViewer: DiffStub } } });
  const diff = wrapper.get(".diff-stub");
  expect(diff.attributes("data-new")).toBe("false");
  expect(diff.attributes("data-original")).toBe("");
  wrapper.unmount();
});

it("marks only a null oldText change as a new file", async () => {
  const DiffStub = { props: ["path", "original", "modified", "newFile"], template: '<div class="diff-stub" :data-new="String(newFile)" :data-original="original" />' };
  const wrapper = mount(AgentTool, { props: { block: block([change("src/existing.py"), { path: "src/created.py", oldText: null, newText: "new", applied: false }]) }, global: { stubs: { DiffViewer: DiffStub } } });
  expect(wrapper.get(".diff-stub").attributes("data-new")).toBe("false");
  await wrapper.get('[role="tab"][title="src/created.py"]').trigger("click");
  const created = wrapper.get(".diff-stub");
  expect(created.attributes("data-new")).toBe("true");
  expect(created.attributes("data-original")).toBe("");
});

it("applies only the selected proposal once and exposes an open-file action", async () => {
  const changes = [change("code/a.py"), change("code/b.py")];
  let finish!: (value: { path: string; created: boolean }) => void;
  let applyingChange: AgentChange | null = null;
  const apply = vi.fn((item: AgentChange) => new Promise<{ path: string; created: boolean }>((resolve) => {
    applyingChange = item;
    finish = (value) => { item.applied = true; resolve(value); };
  }));
  const openFile = vi.fn();
  const wrapper = mount(AgentTool, { props: { block: block(changes), applyChange: apply, openFile }, global: { stubs: { DiffViewer: true } } });
  const button = wrapper.get(".agent-tool-change-foot button");
  expect(button.attributes("disabled")).toBeUndefined();
  await button.trigger("click");
  await button.trigger("click");
  expect(apply).toHaveBeenCalledTimes(1);
  expect(wrapper.get(".agent-tool-change-foot button").text()).toContain("应用中");
  expect(applyingChange).toBe(changes[0]);
  finish({ path: "code/a.py", created: false });
  await flushPromises();
  expect(wrapper.get(".agent-tool-apply-result").text()).toContain("已应用 code/a.py");
  expect(changes[1].applied).toBe(false);
  await wrapper.findAll("button").find((item) => item.text() === "打开文件")!.trigger("click");
  expect(openFile).toHaveBeenCalledWith("code/a.py");
  await wrapper.findAll('[role="tab"]')[1].trigger("click");
  expect(wrapper.find(".agent-tool-change-foot").exists()).toBe(true);
});

it("tracks in-flight state per change without blocking a sibling proposal", async () => {
  const changes = [change("code/a.py"), change("code/b.py")];
  const finishes: Array<(value: { path: string; created: boolean }) => void> = [];
  const apply = vi.fn((item: AgentChange) => new Promise<{ path: string; created: boolean }>((resolve) => {
    finishes.push((value) => { item.applied = true; resolve(value); });
  }));
  const wrapper = mount(AgentTool, { props: { block: block(changes), applyChange: apply }, global: { stubs: { DiffViewer: true } } });
  await wrapper.get(".agent-tool-change-foot button").trigger("click");
  await wrapper.findAll('[role="tab"]')[1].trigger("click");
  await wrapper.get(".agent-tool-change-foot button").trigger("click");
  expect(apply).toHaveBeenCalledTimes(2);
  finishes[0]({ path: "code/a.py", created: false });
  await flushPromises();
  finishes[1]({ path: "code/b.py", created: true });
  await flushPromises();
  expect(wrapper.get(".agent-tool-apply-result").text()).toContain("已创建 code/b.py");
  expect(changes[0].applied).toBe(true);
  expect(changes[1].applied).toBe(true);
});

it("reports a written change whose workspace refresh failed without offering a duplicate write", async () => {
  const item = change("code/a.py");
  const apply = vi.fn(async () => { item.applied = true; throw new Error("无法读取项目树"); });
  const wrapper = mountTool([item], apply);
  await wrapper.get(".agent-tool-change-foot button").trigger("click");
  await flushPromises();
  const message = wrapper.get(".agent-tool-apply-result");
  expect(message.text()).toContain("已写入，但刷新失败：无法读取项目树");
  expect(message.classes()).not.toContain("is-error");
  expect(wrapper.find(".agent-tool-change-foot button").exists()).toBe(false);
});

it("keeps the Diff and error when applying conflicts", async () => {
  const wrapper = mountTool([change("code/a.py")], vi.fn().mockRejectedValue(new Error("文件内容已变化")));
  await wrapper.get(".agent-tool-change-foot button").trigger("click");
  await flushPromises();
  expect(wrapper.get(".agent-tool-apply-result").text()).toContain("应用失败：文件内容已变化");
  expect(wrapper.find(".agent-tool-diff").exists()).toBe(true);
  expect(wrapper.get(".agent-tool-change-foot button").attributes("disabled")).toBeUndefined();
});

it("has no apply control for applied or unavailable proposals", () => {
  const applied = mountTool([change("code/a.py", true)], vi.fn());
  expect(applied.find(".agent-tool-change-foot button").exists()).toBe(false);
  const noOpen = mount(AgentTool, { props: { block: block([change("code/a.py", true)]), applyChange: vi.fn() }, global: { stubs: { DiffViewer: true } } });
  expect(noOpen.text()).toContain("已写入 · 只读");
  expect(noOpen.find(".agent-tool-change-foot button").exists()).toBe(false);
  const unavailable = mountTool([change("code/a.py")]);
  expect(unavailable.get(".agent-tool-change-foot button").attributes("disabled")).toBeDefined();
});
