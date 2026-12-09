import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, h, nextTick, reactive } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import AgentSettingsDialog from "../AgentSettingsDialog.vue";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { BridgeKey } from "../../lib/bridge";

afterEach(() => { document.body.innerHTML = ""; document.body.style.overflow = ""; document.documentElement.style.overflow = ""; });

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

function setup(loadRuntimeSettings: (runtime: string) => Promise<unknown> = async () => null) {
  const state = reactive({ settingsOpen: false, settingsSection: "connection", settings: null as null | { agentRuntime?: string },
    runtimeCapabilities: [], localAgents: [], agentModels: [], agentModelsLoading: false,
    agentCatalog: null, agentCatalogLoading: false, agentCatalogError: null,
    agentModelsError: null, agentModelsFetched: false, error: null, settingsSaving: false });
  const agent = { state, loadRuntimeSettings, refreshCatalog: async () => {},
    clearModels: vi.fn(), closeSettings: vi.fn(() => { state.settingsOpen = false; }) };
  const root = document.createElement("div"); document.body.append(root);
  const host = defineComponent({ setup: () => () => h("div", [
    h("button", { id: "trigger", onClick: () => { state.settingsOpen = true; } }, "Open"),
    state.settingsOpen ? h(AgentSettingsDialog) : null,
  ]) });
  const wrapper = mount(host, { attachTo: root, global: { provide: {
    [AgentSessionKey as symbol]: agent, [BridgeKey as symbol]: {},
  } } });
  return { wrapper, state, agent };
}

it("teleports, locks scrolling, traps focus and restores it on Escape", async () => {
  document.body.style.overflow = "auto";
  document.documentElement.style.overflow = "scroll";
  const { wrapper, state } = setup();
  const trigger = document.querySelector<HTMLButtonElement>("#trigger")!;
  trigger.focus(); trigger.click(); await flushPromises();
  const backdrop = document.body.querySelector<HTMLElement>(":scope > .agent-settings-backdrop")!;
  expect(backdrop).toBeTruthy();
  const dialog = backdrop.querySelector<HTMLElement>('[role="dialog"]')!;
  expect(dialog.contains(document.activeElement)).toBe(true);
  expect(document.body.style.overflow).toBe("hidden");
  expect(document.documentElement.style.overflow).toBe("hidden");
  const first = dialog.querySelector<HTMLElement>('button:not([disabled])')!;
  first.focus();
  first.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", shiftKey: true, bubbles: true, cancelable: true }));
  expect(dialog.contains(document.activeElement)).toBe(true);
  expect(document.activeElement).not.toBe(first);
  document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await nextTick();
  expect(state.settingsOpen).toBe(false);
  expect(document.body.querySelector(":scope > .agent-settings-backdrop")).toBeNull();
  expect(document.activeElement).toBe(trigger);
  expect(document.body.style.overflow).toBe("auto");
  expect(document.documentElement.style.overflow).toBe("scroll");
  wrapper.unmount();
});

it("keeps a user-chosen runtime when the initial settings load finishes late", async () => {
  const { wrapper, state } = setup();
  document.querySelector<HTMLButtonElement>("#trigger")!.click();
  await flushPromises();
  const select = document.body.querySelector<HTMLSelectElement>("[data-runtime-select]")!;
  select.value = "opencode";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await nextTick();
  expect(select.value).toBe("opencode");

  state.settings = { agentRuntime: "claude" };
  await flushPromises();
  expect(select.value).toBe("opencode");
  wrapper.unmount();
});

it("allows runtime switching but waits for the selected runtime before enabling field edits", async () => {
  const pending = deferred<unknown>();
  const { wrapper } = setup((runtime) => runtime === "opencode" ? pending.promise : Promise.resolve(null));
  document.querySelector<HTMLButtonElement>("#trigger")!.click();
  await flushPromises();
  const select = document.body.querySelector<HTMLSelectElement>("[data-runtime-select]")!;
  const program = document.body.querySelector<HTMLInputElement>(".agent-settings input[type=text]")!;
  select.value = "opencode";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await nextTick();
  expect(select.disabled).toBe(false);
  expect(program.disabled).toBe(true);
  pending.resolve({ program: "opencode.exe", args: [], config: [] });
  await flushPromises();
  expect(program.value).toBe("opencode.exe");
  expect(program.disabled).toBe(false);
  wrapper.unmount();
});

it("closes on the backdrop, but not when pressing inside the dialog", async () => {
  const { wrapper, state } = setup();
  document.querySelector<HTMLButtonElement>("#trigger")!.click(); await flushPromises();
  const backdrop = document.body.querySelector<HTMLElement>(":scope > .agent-settings-backdrop")!;
  backdrop.querySelector<HTMLElement>('[role="dialog"]')!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(state.settingsOpen).toBe(true);
  backdrop.dispatchEvent(new MouseEvent("click", { bubbles: true })); await nextTick();
  expect(state.settingsOpen).toBe(false);
  wrapper.unmount();
});
