import { mount } from "@vue/test-utils";
import { nextTick, reactive, ref } from "vue";
import { expect, it, vi } from "vitest";
import AgentPanel from "../AgentPanel.vue";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { WorkspaceKey } from "../../composables/useWorkspace";

function panel(historyWarning: string | null = null) {
  const state = reactive({
    messages: [],
    live: null,
    prompt: "",
    running: false,
    permission: null,
    permissionBusy: false,
    error: null,
    historyWarning,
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
  });
  const dismissHistoryWarning = vi.fn(() => {
    state.historyWarning = null;
  });
  const copyHistoryRaw = vi.fn(async () => true);
  const agent = {
    state,
    configured: ref(false),
    runtimeLabel: ref("未配置"),
    context: ref({
      projectName: "Demo",
      projectRoot: "/work/demo",
      filePath: null,
      fileLabel: "未选择文件",
      startLine: null,
      endLine: null,
      selectionText: "",
      selectionChars: 0,
      theoryPath: null,
    }),
    canCopyHistoryRaw: ref(false),
    historyReplacementRequired: ref(false),
    copyHistoryRaw,
    dismissHistoryWarning,
    openSettings: vi.fn(),
    clear: vi.fn(),
    send: vi.fn(),
    stop: vi.fn(),
    respond: vi.fn(),
    openSettingsSection: vi.fn(),
    closeSettings: vi.fn(),
    saveSettings: vi.fn(),
    setPermission: vi.fn(),
  };
  const workspace = {
    state: { project: { name: "Demo", root: "/work/demo" } },
  };
  const wrapper = mount(AgentPanel, {
    global: {
      provide: {
        [AgentSessionKey]: agent,
        [WorkspaceKey]: workspace,
      },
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

it("renders a dismissible history warning in the Agent panel", async () => {
  const { agent, wrapper } = panel("Agent 历史记录保存失败：quota exceeded。");
  const banner = wrapper.get(".agent-history-warning");
  expect(banner.attributes("role")).toBe("alert");
  expect(banner.text()).toContain("保存失败");
  expect(banner.text()).not.toContain("复制原始内容");

  await banner.get("button").trigger("click");
  expect(agent.dismissHistoryWarning).toHaveBeenCalledTimes(1);
  await nextTick();
  expect(wrapper.find(".agent-history-warning").exists()).toBe(false);
  wrapper.unmount();
});

it("keeps copy reachable and hides Close until copying succeeds", async () => {
  const { agent, wrapper } = panel("原始内容无法备份，历史保存已暂停。");
  agent.canCopyHistoryRaw.value = true;
  agent.historyReplacementRequired.value = true;
  await nextTick();

  const labels = () => wrapper.get(".agent-history-warning").findAll("button").map((button) => button.text());
  expect(labels()).toContain("复制原始内容");
  expect(labels()).not.toContain("关闭");

  await wrapper.get(".agent-history-warning").findAll("button")[0].trigger("click");
  agent.historyReplacementRequired.value = false;
  await nextTick();
  expect(labels()).toContain("关闭");
  wrapper.unmount();
});

it("offers copying the raw value when no backup could be written", async () => {
  const { agent, wrapper } = panel("原始内容无法备份。");
  agent.canCopyHistoryRaw.value = true;
  await nextTick();

  const buttons = wrapper.get(".agent-history-warning").findAll("button");
  const copy = buttons.find((button) => button.text() === "复制原始内容");
  expect(copy).toBeTruthy();
  await copy!.trigger("click");
  await nextTick();

  expect(agent.copyHistoryRaw).toHaveBeenCalledTimes(1);
  expect(copy!.text()).toBe("已复制");
  wrapper.unmount();
});
