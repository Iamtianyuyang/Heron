import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { reactive } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import AgentSettingsDialog from "../AgentSettingsDialog.vue";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { BridgeKey } from "../../lib/bridge";
import type { AgentRuntimeSettings } from "../../lib/types";

enableAutoUnmount(afterEach);

function fixture() {
  const stored: Record<string, AgentRuntimeSettings> = {
    acp: { runtime: "acp", program: "python", args: [], model: "fast", reasoning: null, config: [] },
    opencode: { runtime: "opencode", program: "other", args: [], model: "fast", reasoning: null, config: [{ optionId: "reasoning_effort", value: "low" }] },
  };
  const caps = (runtime: string) => ({ runtime, flags: [], model: { state: "discovered" }, reasoning: { state: "discovered", source: "acp_session", modelDependent: false, values: [], default: null }, tools: { state: "unsupported" }, plugins: { state: "unsupported" }, mcp: { state: "unsupported" } });
  const state = reactive({ settingsOpen: true, settingsSection: "reasoning", settings: { agentRuntime: "acp" }, runtimeCapabilities: [caps("acp"), caps("opencode")], agentCatalog: null as any, agentModels: [] as any[], agentModelsLoading: false, agentCatalogLoading: false, agentCatalogError: null as string | null, agentModelsError: null as string | null, agentModelsFetched: false, localAgents: [], error: null, settingsSaving: false });
  let pendingDiscovery: Promise<void> | null = null;
  let failNextLoad = false;
  let discoveryResult: "ok" | "failed" | "empty" | "restricted" = "ok";
  let discoveryRequest = 0;
  const saveSettings = vi.fn(async (program, args, runtime, model, reasoning, config) => {
    stored[runtime] = { runtime, program, args, model, reasoning, config };
  });
  const agent = {
    state,
    loadRuntimeSettings: async (runtime: string) => {
      if (failNextLoad) { failNextLoad = false; return null; }
      return structuredClone(stored[runtime] ?? null);
    },
    refreshCatalog: async (runtime: string, _program: string, _args: string[], model: string | null) => {
      const request = ++discoveryRequest;
      const result = discoveryResult;
      discoveryResult = "ok";
      state.agentCatalog = null;
      state.agentModels = [];
      state.agentCatalogError = null;
      state.agentModelsError = null;
      state.agentCatalogLoading = true;
      if (pendingDiscovery) {
        const pending = pendingDiscovery;
        pendingDiscovery = null;
        await pending;
      }
      if (request !== discoveryRequest) return;
      if (result === "failed") {
        state.agentCatalogError = "offline";
        state.agentModelsError = "offline";
        state.agentCatalogLoading = false;
        return;
      }
      if (result === "empty") {
        state.agentCatalog = { models: [], discoveryError: null, configOptions: [] };
        state.agentModelsFetched = true;
        state.agentCatalogLoading = false;
        return;
      }
      const levels = model === "slow" || result === "restricted" ? ["low", "medium"] : ["low", "medium", "high"];
      state.agentModels = [
        { id: "fast", name: "Fast", current: true, defaultReasoning: null, reasoningLevels: [] },
        { id: "slow", name: "Slow", current: false, defaultReasoning: null, reasoningLevels: [] },
      ];
      state.agentCatalog = { models: state.agentModels, discoveryError: null, configOptions: [
        { id: runtime === "opencode" ? "reasoning_effort" : "thought_level", name: "Thought level", category: "thought_level", description: null, kind: "select", current: "medium", values: levels.map(id => ({ id, name: id })) },
        { id: "mode", name: "Mode", category: "mode", description: null, kind: "select", current: "code", values: [{ id: "code", name: "Code" }, { id: "ask", name: "Ask" }] },
      ] };
      state.agentModelsFetched = true;
      state.agentCatalogLoading = false;
    },
    clearModels: () => { state.agentCatalog = null; state.agentModels = []; },
    closeSettings: vi.fn(), saveSettings,
  };
  const open = () => mount(AgentSettingsDialog, { global: { stubs: { teleport: true }, provide: { [AgentSessionKey as symbol]: agent, [BridgeKey as symbol]: {} } } });
  return { open, stored, saveSettings, state, delayNextDiscovery(pending: Promise<void>) { pendingDiscovery = pending; }, nextResult(result: "failed" | "empty" | "restricted") { discoveryResult = result; }, failNextLoad() { failNextLoad = true; } };
}

it("restores saved ACP reasoning over discovery defaults after reopening and saving another field", async () => {
  const f = fixture();
  const first = f.open();
  await flushPromises();
  expect((first.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe("medium");
  await first.get('[data-reasoning-state="ready"] select').setValue("high");
  await first.get('.agent-settings footer .primary-button').trigger('click');
  await flushPromises();
  expect(f.stored.acp.config).toEqual([{ optionId: "thought_level", value: "high" }]);
  first.unmount();
  const reopened = f.open();
  await flushPromises();
  expect((reopened.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe("high");
  await reopened.get('[role="tab"][aria-selected="false"]').trigger('click');
  await reopened.get('input[placeholder="可执行文件或解释器路径"]').setValue('python-updated');
  await reopened.get('.agent-settings footer .primary-button').trigger('click');
  await flushPromises();
  expect(f.stored.acp.config).toEqual([{ optionId: "thought_level", value: "high" }]);
  reopened.unmount();
});

it("keeps saved options after a settings read failure and restores them only after a successful retry", async () => {
  const f = fixture();
  f.stored.acp.config = [{ optionId: "thought_level", value: "high" }, { optionId: "mode", value: "ask" }];
  const wrapper = f.open();
  await flushPromises();
  f.failNextLoad();
  await (wrapper.vm as unknown as { loadRuntimeSettings: (runtime: string) => Promise<void> }).loadRuntimeSettings('acp');
  await flushPromises();
  const save = () => wrapper.get('.agent-settings footer .primary-button');
  expect(save().attributes('disabled')).toBeDefined();
  expect(wrapper.text()).toContain('无法读取该运行时的已保存设置');
  await save().trigger('click');
  expect(f.saveSettings).not.toHaveBeenCalled();
  expect(wrapper.text()).not.toContain('无法从空');
  await wrapper.findAll('button').find((button) => button.text() === '重试读取')!.trigger('click');
  await flushPromises();
  expect(save().attributes('disabled')).toBeUndefined();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === '思考强度')!.trigger('click');
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe('high');
  await save().trigger('click');
  expect(f.stored.acp.config).toEqual([{ optionId: 'thought_level', value: 'high' }, { optionId: 'mode', value: 'ask' }]);
  wrapper.unmount();
});

it("does not lose saved reasoning while changed connection settings are being rediscovered", async () => {
  const f = fixture();
  f.stored.acp.config = [{ optionId: "thought_level", value: "high" }];
  const wrapper = f.open();
  await flushPromises();
  let release!: () => void;
  f.delayNextDiscovery(new Promise<void>((resolve) => { release = resolve; }));
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "连接")!.trigger("click");
  await wrapper.get('input[placeholder="可执行文件或解释器路径"]').setValue("python-updated");
  const save = () => wrapper.get('.agent-settings footer .primary-button');
  expect(save().attributes("disabled")).toBeDefined();
  expect(f.saveSettings).not.toHaveBeenCalled();
  release();
  await flushPromises();
  expect(save().attributes("disabled")).toBeUndefined();
  await save().trigger("click");
  expect(f.stored.acp.config).toEqual([{ optionId: "thought_level", value: "high" }]);
  wrapper.unmount();
});

it.each(["failed", "empty"] as const)("does not overwrite saved ACP options when discovery is %s, and allows retry", async (result) => {
  const f = fixture();
  f.stored.acp.config = [{ optionId: "thought_level", value: "high" }, { optionId: "mode", value: "ask" }];
  f.nextResult(result);
  const wrapper = f.open();
  await flushPromises();
  const save = () => wrapper.get('.agent-settings footer .primary-button');
  expect(save().attributes('disabled')).toBeDefined();
  expect(wrapper.text()).toContain("无法验证已保存的 ACP 配置");
  if (result === 'failed') expect(wrapper.text()).toContain('offline');
  expect(f.saveSettings).not.toHaveBeenCalled();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "模型")!.trigger("click");
  await wrapper.get('[data-refresh-models]').trigger('click');
  await flushPromises();
  expect(save().attributes('disabled')).toBeUndefined();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger('click');
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe('high');
  await save().trigger('click');
  expect(f.stored.acp.config).toEqual([{ optionId: 'thought_level', value: 'high' }, { optionId: 'mode', value: 'ask' }]);
  wrapper.unmount();
});

it("keeps a newer user choice when an older model discovery finishes late", async () => {
  const f = fixture();
  const wrapper = f.open();
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "高级参数")!.trigger('click');
  let finishA!: () => void;
  let finishB!: () => void;
  f.delayNextDiscovery(new Promise<void>((resolve) => { finishA = resolve; }));
  await wrapper.get('input[placeholder="留空使用 Agent 默认模型"]').setValue('slow');
  f.delayNextDiscovery(new Promise<void>((resolve) => { finishB = resolve; }));
  await wrapper.get('input[placeholder="留空使用 Agent 默认模型"]').setValue('fast');
  finishB();
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger('click');
  await wrapper.get('[data-reasoning-state="ready"] select').setValue('high');
  finishA();
  await flushPromises();
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe('high');
  wrapper.unmount();
});

it("does not apply a discovery result after its connection inputs changed", async () => {
  const f = fixture();
  const wrapper = f.open();
  await flushPromises();
  await wrapper.get('[data-reasoning-state="ready"] select').setValue('high');
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "模型")!.trigger('click');
  let finish!: () => void;
  f.delayNextDiscovery(new Promise<void>((resolve) => { finish = resolve; }));
  f.nextResult('restricted');
  await wrapper.get('[data-refresh-models]').trigger('click');
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "连接")!.trigger('click');
  const input = wrapper.get('input[placeholder="可执行文件或解释器路径"]');
  (input.element as HTMLInputElement).value = 'changed-but-not-discovered';
  await input.trigger('input');
  finish();
  await flushPromises();
  await input.setValue('python');
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger('click');
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe('high');
  wrapper.unmount();
});

it.each(["new-first", "old-first"] as const)("restores saved ACP reasoning from the accepted catalog when %s", async (order) => {
  const f = fixture();
  f.stored.acp.config = [{ optionId: "thought_level", value: "high" }];
  let finishA!: () => void;
  let finishB!: () => void;
  f.delayNextDiscovery(new Promise<void>((resolve) => { finishA = resolve; }));
  const wrapper = f.open();
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "连接")!.trigger('click');
  f.delayNextDiscovery(new Promise<void>((resolve) => { finishB = resolve; }));
  await wrapper.get('input[placeholder="可执行文件或解释器路径"]').setValue('python-again');
  if (order === 'new-first') {
    finishB();
    await flushPromises();
    await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger('click');
    expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe('high');
    finishA();
  } else {
    finishA();
    await flushPromises();
    finishB();
  }
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger('click');
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe('high');
  wrapper.unmount();
});

it("keeps an unsaved reasoning choice when the newly selected model supports it", async () => {
  const f = fixture();
  const wrapper = f.open();
  await flushPromises();
  await wrapper.get('[data-reasoning-state="ready"] select').setValue('high');
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "高级参数")!.trigger('click');
  await wrapper.get('input[placeholder="留空使用 Agent 默认模型"]').setValue('another-fast');
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger('click');
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe('high');
  wrapper.unmount();
});

it("uses discovery's default when no ACP reasoning was saved", async () => {
  const f = fixture();
  const wrapper = f.open();
  await flushPromises();
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe("medium");
  wrapper.unmount();
});

it("does not reuse an incompatible saved value after changing models", async () => {
  const f = fixture();
  f.stored.acp.config = [{ optionId: "thought_level", value: "high" }];
  const wrapper = f.open();
  await flushPromises();
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe("high");
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "模型")!.trigger("click");
  await wrapper.findAll('.model-option').find((button) => button.text().includes("Slow"))!.trigger("click");
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger("click");
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe("medium");
  await wrapper.get('.agent-settings footer .primary-button').trigger('click');
  expect(f.stored.acp.config).toEqual([{ optionId: "thought_level", value: "medium" }]);
  wrapper.unmount();
});

it("clears a saved ACP reasoning value that the saved model no longer offers", async () => {
  const f = fixture();
  f.stored.acp.model = "slow";
  f.stored.acp.config = [{ optionId: "thought_level", value: "high" }];
  const wrapper = f.open();
  await flushPromises();
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe("medium");
  expect(wrapper.text()).toContain("已清除不适用于当前模型的思考强度");
  await wrapper.get('.agent-settings footer .primary-button').trigger('click');
  expect(f.stored.acp.config).toEqual([{ optionId: "thought_level", value: "medium" }]);
  wrapper.unmount();
});

it("restores each runtime's own ACP option id and value when switching", async () => {
  const f = fixture();
  f.stored.acp.config = [{ optionId: "thought_level", value: "high" }];
  const wrapper = f.open();
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "连接")!.trigger("click");
  await wrapper.get('[data-runtime-select]').setValue("opencode");
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger("click");
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe("low");
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "连接")!.trigger("click");
  await wrapper.get('[data-runtime-select]').setValue("acp");
  await flushPromises();
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "思考强度")!.trigger("click");
  expect((wrapper.get('[data-reasoning-state="ready"] select').element as HTMLSelectElement).value).toBe("high");
  wrapper.unmount();
});
