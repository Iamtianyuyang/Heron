import { expect, it, vi } from "vitest";
import { mount } from "@vue/test-utils";
import { AgentSessionKey } from "../../composables/useAgentSession";
import AgentPanel from "../AgentPanel.vue";

vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
window.HTMLElement.prototype.scrollTo = function () {};

it("renders one Agent title at dock level and a compact control head", async () => {
  const agent = {
    state: {
      messages: [], live: null, prompt: "", running: false, permission: null,
      permissionBusy: false, error: null, connected: false, sendFailed: false,
      settings: null, settingsOpen: false, settingsLoading: false, settingsSaving: false,
      permissionSaving: false, localAgents: [], agentModels: [], agentModelsLoading: false,
      agentModelsError: null, agentModelsFetched: false,
    },
    configured: { value: false },
    runtimeLabel: { value: "未配置" },
    context: { value: {
      projectName: "Project", projectRoot: "C:/project", filePath: null,
      fileLabel: "未选择文件", startLine: null, endLine: null,
      selectionText: "", selectionChars: 0, theoryPath: null,
    } },
    openSettings: vi.fn(),
  };
  const wrapper = mount(AgentPanel, {
    attachTo: document.body,
    global: {
      provide: { [AgentSessionKey]: agent },
      stubs: {
        AgentContextBar: { template: '<div class="agent-context-stub" />' },
        AgentPromptInput: { template: '<div />' },
      },
    },
  });
  await wrapper.vm.$nextTick();
  const head = wrapper.get(".agent-head");
  expect(wrapper.find(".agent-name").exists()).toBe(false);
  expect(document.querySelector(".agent-head")?.getAttribute("aria-label") ?? null).not.toBe("Coding Agent");
  expect(head.findAll(".agent-sub")).toHaveLength(1);
  expect(head.text()).not.toContain("Coding Agent");
  expect(wrapper.get('button[aria-label="隐藏 Agent 面板"]')).toBeTruthy();
  wrapper.unmount();
});
