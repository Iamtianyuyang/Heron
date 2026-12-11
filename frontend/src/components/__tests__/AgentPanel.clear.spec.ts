import { mount } from "@vue/test-utils";
import { nextTick, reactive, ref } from "vue";
import { expect, it, vi } from "vitest";
import AgentPanel from "../AgentPanel.vue";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { WorkspaceKey } from "../../composables/useWorkspace";

function panel(overrides: Record<string, unknown> = {}) {
  const state = reactive({
    messages: [{ id: 1, role: "user", text: "hello", blocks: [] }],
    live: null,
    prompt: "",
    running: false,
    permission: null,
    permissionBusy: false,
    error: null,
    historyWarning: null,
    historyWarningDetail: null,
    connected: false,
    sendFailed: false,
    settings: null,
    settingsOpen: false,
    settingsSection: "connection",
    settingsLoading: false,
    settingsSaving: false,
    permissionSaving: false,
    localAgents: [],
    agentModels: [],
    agentModelsLoading: false,
    agentModelsError: null,
    agentModelsFetched: false,
    runtimeCapabilities: [],
    runtimeSettings: null,
    agentCatalog: null,
    agentCatalogLoading: false,
    agentCatalogError: null,
    ...overrides,
  });
  const clear = vi.fn();
  const agent = {
    state,
    configured: ref(false),
    runtimeLabel: ref("未配置"),
    context: ref({
      projectName: "Demo", projectRoot: "/work/demo", filePath: null,
      fileLabel: "未选择文件", startLine: null, endLine: null,
      selectionText: "", selectionChars: 0, theoryPath: null,
    }),
    canCopyHistoryRaw: ref(false),
    historyReplacementRequired: ref(false),
    copyHistoryRaw: vi.fn(async () => true),
    dismissHistoryWarning: vi.fn(),
    openSettings: vi.fn(), clear, send: vi.fn(), stop: vi.fn(), respond: vi.fn(),
    openSettingsSection: vi.fn(), closeSettings: vi.fn(), saveSettings: vi.fn(), setPermission: vi.fn(),
  };
  const workspace = { state: { project: { name: "Demo", root: "/work/demo" } } };
  const wrapper = mount(AgentPanel, {
    global: {
      provide: { [AgentSessionKey]: agent, [WorkspaceKey]: workspace },
      stubs: {
        AgentContextBar: { template: "<div />" },
        AgentConversation: { template: "<div><slot /></div>" },
        AgentMessage: { template: "<div />" },
        AgentConfirmation: { template: "<div />" },
        AgentPromptInput: { template: "<div />" },
      },
    },
  });
  return { agent, wrapper };
}

it("asks for confirmation before clearing an idle conversation", async () => {
  const { agent, wrapper } = panel();
  const clear = wrapper.get('button[aria-label="清空对话"]');
  await clear.trigger("click");
  expect(agent.clear).not.toHaveBeenCalled();
  expect(wrapper.find(".agent-clear-confirm").exists()).toBe(true);
  await wrapper.get(".agent-clear-confirm .agent-clear-cancel").trigger("click");
  expect(wrapper.find(".agent-clear-confirm").exists()).toBe(false);
  expect(agent.clear).not.toHaveBeenCalled();
  await clear.trigger("click");
  await wrapper.get(".agent-clear-confirm .agent-clear-confirm-action").trigger("click");
  expect(agent.clear).toHaveBeenCalledTimes(1);
  expect(wrapper.find(".agent-clear-confirm").exists()).toBe(false);
});

it("disables clearing while a reply is running or streaming", async () => {
  const running = panel({ running: true });
  const runningButton = running.wrapper.get('button[aria-label="清空对话"]');
  expect(runningButton.attributes("disabled")).toBeDefined();
  expect(runningButton.attributes("title")).toContain("请先停止");
  expect(running.wrapper.find(".agent-clear-confirm").exists()).toBe(false);
  const live = panel({ live: { text: "streaming" } });
  expect(live.wrapper.get('button[aria-label="清空对话"]').attributes("disabled")).toBeDefined();
  await nextTick();
});

it("keeps the button disabled without history or a live reply", () => {
  const empty = panel({ messages: [] });
  expect(empty.wrapper.get('button[aria-label="清空对话"]').attributes("disabled")).toBeDefined();
});
