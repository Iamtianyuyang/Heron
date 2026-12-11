import { mount } from "@vue/test-utils";
import { DockviewVue, type DockviewApi, type DockviewReadyEvent } from "dockview-vue";
import { nextTick } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import WorkspaceView from "../WorkspaceView.vue";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";
import { workspaceLayoutKeys } from "../../lib/workspaceLayoutStorage";

vi.mock("../../lib/monaco", () => ({ MONACO_THEME: "heron-workbench", monaco: { editor: { getEditors: () => [] } } }));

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

async function mountWorkspace(width: number) {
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
  await vi.advanceTimersByTimeAsync(700);
  return { wrapper, api, responsiveKey: workspaceLayoutKeys(projectRoot).responsive };
}

function savedResponsive(key: string) {
  return JSON.parse(localStorage.getItem(key)!);
}

async function openSettings(wrapper: Awaited<ReturnType<typeof mountWorkspace>>["wrapper"]) {
  wrapper.vm.openSettings();
  await vi.waitFor(() => expect(document.body.querySelectorAll(closeSelector)).toHaveLength(1));
}

async function closeSettings() {
  document.body.querySelector<HTMLButtonElement>(closeSelector)!.click();
  await nextTick();
  expect(document.body.querySelector(closeSelector)).toBeNull();
}

function expectUnchanged(api: DockviewApi, before: unknown, activePanel: unknown, responsive: unknown, key: string) {
  expect(api.toJSON()).toEqual(before);
  expect(api.activePanel).toBe(activePanel);
  expect(savedResponsive(key)).toEqual(responsive);
}

it.each([
  { width: 960 },
  { width: 1440 },
])("opens and closes settings with the Agent hidden at $width px", async ({ width }) => {
  const { wrapper, api, responsiveKey } = await mountWorkspace(width);
  expect(api.getPanel("agent")).toBeUndefined();
  const before = api.toJSON();
  const activePanel = api.activePanel;
  const responsive = savedResponsive(responsiveKey);
  expect(responsive.autoClosed.agent).toBe(false);
  const addPanel = vi.spyOn(api, "addPanel");
  const removePanel = vi.spyOn(api, "removePanel");

  await openSettings(wrapper);
  expect(Boolean(api.getPanel("agent")), "opening settings must not create an Agent dock").toBe(false);
  expectUnchanged(api, before, activePanel, responsive, responsiveKey);
  await closeSettings();
  expectUnchanged(api, before, activePanel, responsive, responsiveKey);
  expect(addPanel).not.toHaveBeenCalled();
  expect(removePanel).not.toHaveBeenCalled();
  wrapper.unmount();
  unmount = undefined;
});

it("starts and resets a fresh layout with the Agent closed and project navigation open", async () => {
  const { wrapper, api } = await mountWorkspace(1440);
  expect(api.getPanel("agent")).toBeUndefined();
  expect(api.getPanel("resources")).toBeDefined();
  wrapper.vm.toggleAgent();
  await vi.advanceTimersByTimeAsync(700);
  expect(api.getPanel("agent")).toBeDefined();
  wrapper.vm.resetLayout();
  await vi.advanceTimersByTimeAsync(700);
  expect(api.getPanel("agent")).toBeUndefined();
  expect(api.getPanel("resources")).toBeDefined();
});

it("keeps an open Agent dock, layout, and responsive metadata at 1440 px", async () => {
  const { wrapper, api, responsiveKey } = await mountWorkspace(1440);
  expect(api.getPanel("agent")).toBeUndefined();
  wrapper.vm.toggleAgent();
  await vi.advanceTimersByTimeAsync(700);
  expect(api.getPanel("agent")).toBeDefined();
  const before = api.toJSON();
  const activePanel = api.activePanel;
  const responsive = savedResponsive(responsiveKey);
  expect(responsive.autoClosed.agent).toBe(false);
  const addPanel = vi.spyOn(api, "addPanel");
  const removePanel = vi.spyOn(api, "removePanel");

  await openSettings(wrapper);
  expect(api.getPanel("agent")).toBeDefined();
  expectUnchanged(api, before, activePanel, responsive, responsiveKey);
  await closeSettings();
  expect(api.getPanel("agent")).toBeDefined();
  expectUnchanged(api, before, activePanel, responsive, responsiveKey);
  expect(addPanel).not.toHaveBeenCalled();
  expect(removePanel).not.toHaveBeenCalled();
  wrapper.unmount();
  unmount = undefined;
});

it("keeps a manually reopened Agent dock and layout at 960 px", async () => {
  const { wrapper, api, responsiveKey } = await mountWorkspace(960);
  expect(api.getPanel("agent")).toBeUndefined();
  wrapper.vm.toggleAgent();
  await vi.advanceTimersByTimeAsync(700);
  expect(api.getPanel("agent")).toBeDefined();
  const before = api.toJSON();
  const activePanel = api.activePanel;
  const responsive = savedResponsive(responsiveKey);
  expect(responsive.autoClosed.agent).toBe(false);
  const addPanel = vi.spyOn(api, "addPanel");
  const removePanel = vi.spyOn(api, "removePanel");

  await openSettings(wrapper);
  expect(api.getPanel("agent")).toBeDefined();
  expectUnchanged(api, before, activePanel, responsive, responsiveKey);
  await closeSettings();
  expect(api.getPanel("agent")).toBeDefined();
  expectUnchanged(api, before, activePanel, responsive, responsiveKey);
  expect(addPanel).not.toHaveBeenCalled();
  expect(removePanel).not.toHaveBeenCalled();
  wrapper.unmount();
  unmount = undefined;
});

it("unmounts with settings open without an error or panel mutation", async () => {
  const { wrapper, api } = await mountWorkspace(1440);
  const addPanel = vi.spyOn(api, "addPanel");
  const removePanel = vi.spyOn(api, "removePanel");
  await openSettings(wrapper);
  expect(document.body.querySelector(closeSelector)).not.toBeNull();
  expect(document.body.style.overflow).toBe("hidden");

  expect(() => wrapper.unmount()).not.toThrow();
  unmount = undefined;
  expect(addPanel).not.toHaveBeenCalled();
  expect(removePanel).not.toHaveBeenCalled();
  expect(document.body.querySelector(closeSelector)).toBeNull();
  expect(document.body.style.overflow).toBe("");
});
