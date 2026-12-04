import { mount } from "@vue/test-utils";
import { DockviewVue, type DockviewReadyEvent } from "dockview-vue";
import { nextTick } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import WorkspaceView from "../WorkspaceView.vue";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";
import { workspaceLayoutKeys } from "../../lib/workspaceLayoutStorage";

vi.mock("../../lib/monaco", () => ({ monaco: { editor: { getEditors: () => [] } } }));

const projectRoot = "C:/settings-layout-test";
const closeSelector = 'button[aria-label="关闭 Agent 设置"]';
let unmount: (() => void) | undefined;

afterEach(() => {
  unmount?.();
  unmount = undefined;
  localStorage.clear();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it.each([
  { width: 960, automatic: true },
  { width: 1440, automatic: false },
])("opens and closes settings with the Agent hidden at $width px", async ({ width, automatic }) => {
  vi.useFakeTimers();
  vi.stubGlobal("innerWidth", width);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  const wrapper = mount(WorkspaceView, {
    attachTo: document.body,
    global: {
      provide: {
        [WorkspaceKey]: { state: { project: { root: projectRoot } } },
        [BridgeKey]: {
          getSettings: async () => null,
          listLocalAgents: async () => [],
          listAgentCapabilities: async () => [],
          getAgentRuntimeSettings: async () => null,
          getMemoryStatus: async () => null,
        },
      },
      stubs: {
        CenterWorkspace: true,
        ResourcesPanel: true,
        ModulesPanel: true,
        AgentContextBar: true,
        AgentConversation: true,
        AgentPromptInput: true,
      },
    },
  });
  unmount = () => wrapper.unmount();
  await nextTick();
  const [{ api }] = wrapper.getComponent(DockviewVue).emitted<[DockviewReadyEvent]>("ready")![0];
  await vi.advanceTimersByTimeAsync(300);
  if (!automatic) {
    wrapper.vm.toggleAgent();
    await vi.advanceTimersByTimeAsync(300);
  }
  expect(api.getPanel("agent")).toBeUndefined();
  const before = api.toJSON();
  const responsiveKey = workspaceLayoutKeys(projectRoot).responsive;
  const responsive = JSON.parse(localStorage.getItem(responsiveKey)!);
  expect(responsive.autoClosed.agent).toBe(automatic);
  const addPanel = vi.spyOn(api, "addPanel");
  const removePanel = vi.spyOn(api, "removePanel");
  const activePanel = api.activePanel;

  wrapper.vm.openSettings();
  expect(Boolean(api.getPanel("agent")), "opening settings must not create an Agent dock").toBe(false);
  await vi.waitFor(() => expect(document.body.querySelectorAll(closeSelector)).toHaveLength(1));
  expect(api.toJSON()).toEqual(before);
  expect(api.activePanel).toBe(activePanel);

  document.body.querySelector<HTMLButtonElement>(closeSelector)!.click();
  await nextTick();
  expect(document.body.querySelector(closeSelector)).toBeNull();
  expect(api.toJSON()).toEqual(before);
  expect(api.activePanel).toBe(activePanel);
  expect(addPanel).not.toHaveBeenCalled();
  expect(removePanel).not.toHaveBeenCalled();

  unmount();
  unmount = undefined;
  expect(JSON.parse(localStorage.getItem(responsiveKey)!)).toEqual(responsive);
});
