import { flushPromises, mount } from "@vue/test-utils";
import { reactive } from "vue";
import { expect, it, vi } from "vitest";
import AgentSettingsDialog from "../AgentSettingsDialog.vue";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { BridgeKey } from "../../lib/bridge";

it("distinguishes session events, runtime management and an unintegrated inventory", async () => {
  const reasoning = { state: "unsupported", source: "none", modelDependent: false, optionId: null, values: [], default: null, detail: "" };
  const state = reactive({
    settingsOpen: true, settingsSection: "advanced", settings: { agentRuntime: "acp" },
    runtimeCapabilities: [{ runtime: "acp", flags: [], model: { state: "discovered", detail: "" }, reasoning,
      tools: { state: "session_events", detail: "仅观察会话中的调用，不是工具清单。" },
      plugins: { state: "not_integrated", detail: "Heron 尚未接入插件清单。" },
      mcp: { state: "not_integrated", detail: "Heron 尚未接入 MCP 清单。" } }],
    agentCatalog: null, agentModels: [], agentModelsLoading: false, agentCatalogLoading: false,
    agentCatalogError: null, agentModelsError: null, agentModelsFetched: false, localAgents: [], error: null, settingsSaving: false,
  });
  const wrapper = mount(AgentSettingsDialog, { global: { stubs: { teleport: true }, provide: {
    [AgentSessionKey as symbol]: { state, loadRuntimeSettings: async () => null, refreshCatalog: async () => {}, closeSettings: vi.fn() },
    [BridgeKey as symbol]: {},
  } } });
  await flushPromises();
  const notes = wrapper.get('.capability-notes').text();
  expect(notes).toContain('工具：仅会话事件');
  expect(notes).toContain('插件：Heron 未接入');
  expect(notes).toContain('MCP：Heron 未接入');
  expect(notes).not.toContain('运行时发现');
  expect(wrapper.find('.capability-notes').findAll('button, input, select, textarea, [role="button"], [role="switch"], [role="checkbox"], [role="combobox"]').length).toBe(0);
  state.runtimeCapabilities[0].plugins.state = 'runtime_managed';
  await flushPromises();
  expect(wrapper.get('.capability-notes').text()).toContain('插件：运行时自行管理');
  state.runtimeCapabilities[0].mcp.state = 'discovery_failed';
  state.runtimeCapabilities[0].mcp.detail = '查询失败。';
  state.runtimeCapabilities[0].plugins.state = 'unsupported';
  await flushPromises();
  expect(wrapper.get('.capability-notes').text()).toContain('MCP：发现失败');
  expect(wrapper.get('.capability-notes').text()).toContain('插件：不支持');
  wrapper.unmount();
});
