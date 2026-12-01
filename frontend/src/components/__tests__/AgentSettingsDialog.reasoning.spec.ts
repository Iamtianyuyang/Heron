import { flushPromises, mount } from "@vue/test-utils";
import { reactive } from "vue";
import { expect, it, vi } from "vitest";
import AgentSettingsDialog from "../AgentSettingsDialog.vue";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { BridgeKey } from "../../lib/bridge";
import type { AgentRuntimeSettings } from "../../lib/types";

function fixture() {
  const stored: Record<string, AgentRuntimeSettings> = {
    acp: { runtime: "acp", program: "python", args: [], model: "fast", reasoning: null, config: [] },
    opencode: { runtime: "opencode", program: "other", args: [], model: "fast", reasoning: null, config: [{ optionId: "reasoning_effort", value: "low" }] },
  };
  const caps = (runtime: string) => ({ runtime, flags: [], model: { state: "discovered" }, reasoning: { state: "discovered", source: "acp_session", modelDependent: false, values: [], default: null }, tools: { state: "unsupported" }, plugins: { state: "unsupported" }, mcp: { state: "unsupported" } });
  const state = reactive({ settingsOpen: true, settingsSection: "reasoning", settings: { agentRuntime: "acp" }, runtimeCapabilities: [caps("acp"), caps("opencode")], agentCatalog: null as any, agentModels: [] as any[], agentModelsLoading: false, agentCatalogLoading: false, agentCatalogError: null, agentModelsError: null, agentModelsFetched: false, localAgents: [], error: null, settingsSaving: false });
  let pendingDiscovery: Promise<void> | null = null;
  const saveSettings = vi.fn(async (program, args, runtime, model, reasoning, config) => {
    stored[runtime] = { runtime, program, args, model, reasoning, config };
  });
  const agent = {
    state,
    loadRuntimeSettings: async (runtime: string) => structuredClone(stored[runtime] ?? null),
    refreshCatalog: async (runtime: string, _program: string, _args: string[], model: string | null) => {
      state.agentCatalog = null;
      state.agentModels = [];
      state.agentCatalogLoading = true;
      if (pendingDiscovery) {
        const pending = pendingDiscovery;
        pendingDiscovery = null;
        await pending;
      }
      const levels = model === "slow" ? ["low", "medium"] : ["low", "medium", "high"];
      state.agentModels = [
        { id: "fast", name: "Fast", current: true, defaultReasoning: null, reasoningLevels: [] },
        { id: "slow", name: "Slow", current: false, defaultReasoning: null, reasoningLevels: [] },
      ];
      state.agentCatalog = { models: state.agentModels, discoveryError: null, configOptions: [{ id: runtime === "opencode" ? "reasoning_effort" : "thought_level", name: "Thought level", category: "thought_level", description: null, kind: "select", current: "medium", values: levels.map(id => ({ id, name: id })) }] };
      state.agentModelsFetched = true;
      state.agentCatalogLoading = false;
    },
    clearModels: () => { state.agentCatalog = null; state.agentModels = []; },
    closeSettings: vi.fn(), saveSettings,
  };
  const open = () => mount(AgentSettingsDialog, { global: { provide: { [AgentSessionKey as symbol]: agent, [BridgeKey as symbol]: {} } } });
  return { open, stored, saveSettings, state, delayNextDiscovery(pending: Promise<void>) { pendingDiscovery = pending; } };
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

it("does not lose saved reasoning while changed connection settings are being rediscovered", async () => {
  const f = fixture();
  f.stored.acp.config = [{ optionId: "thought_level", value: "high" }];
  const wrapper = f.open();
  await flushPromises();
  let release!: () => void;
  f.delayNextDiscovery(new Promise<void>((resolve) => { release = resolve; }));
  await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === "连接")!.trigger("click");
  await wrapper.get('input[placeholder="可执行文件或解释器路径"]').setValue("python-updated");
  const save = wrapper.get('.agent-settings footer .primary-button');
  expect(save.attributes("disabled")).toBeDefined();
  expect(f.saveSettings).not.toHaveBeenCalled();
  release();
  await flushPromises();
  expect(save.attributes("disabled")).toBeUndefined();
  await save.trigger("click");
  expect(f.stored.acp.config).toEqual([{ optionId: "thought_level", value: "high" }]);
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
