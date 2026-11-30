import { enableAutoUnmount, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import UnifiedWorkspace from "../UnifiedWorkspace.vue";
import { useWorkMode, WorkModeKey } from "../../composables/useWorkMode";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";

vi.mock("../../panels/SourcePanel.vue", () => ({ default: {} }));
vi.mock("../../panels/TheoryPanel.vue", () => ({ default: {} }));
enableAutoUnmount(afterEach);
afterEach(() => localStorage.clear());

function mountWorkspace() {
  return mount(UnifiedWorkspace, {
    attachTo: document.body,
    global: {
      provide: {
        [WorkModeKey]: useWorkMode(),
        [WorkspaceKey]: { state: { project: { root: "fixture" } } },
        [BridgeKey]: { mode: "unavailable" },
      },
    },
  });
}

it("restores the resized split and keyboard focus after collapsing", async () => {
  const wrapper = mountWorkspace();
  const selector = '[role="separator"]';
  await wrapper.get(selector).trigger("keydown", { key: "ArrowLeft" });
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("61");
  await wrapper.get(selector).trigger("keydown", { key: "End" });
  const restore = wrapper.get('button[aria-label="展开代码窗格"]');
  expect(document.activeElement).toBe(restore.element);
  expect(localStorage.getItem("heron.collapse:fixture:theory")).toBe("right");
  await restore.trigger("click");
  expect(document.activeElement).toBe(wrapper.get(selector).element);
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("61");
});

it("collapses the theory pane on Enter and resets the split on double click", async () => {
  const wrapper = mountWorkspace();
  const selector = '[role="separator"]';
  await wrapper.get(selector).trigger("keydown", { key: "ArrowLeft" });
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("61");
  await wrapper.get(selector).trigger("dblclick");
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("64");
  await wrapper.get(selector).trigger("keydown", { key: "Enter" });
  const restore = wrapper.get('button[aria-label="展开理论窗格"]');
  await restore.trigger("click");
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("64");
});

it("can reverse an edge drag before release and restores the last expanded width", async () => {
  const wrapper = mountWorkspace();
  const panes = wrapper.get(".unified-panes").element;
  vi.spyOn(panes, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 100, 100));
  const divider = wrapper.get('[role="separator"]');
  Object.defineProperty(divider.element, "setPointerCapture", { value: vi.fn() });
  const pointerId = 1;
  await divider.trigger("pointerdown", { pointerId, button: 0 });
  await divider.trigger("pointermove", { pointerId, clientX: 98 });
  expect(divider.attributes("aria-valuenow")).toBe("90");
  await divider.trigger("pointermove", { pointerId, clientX: 75 });
  await divider.trigger("pointerup", { pointerId });
  expect(divider.attributes("aria-valuenow")).toBe("75");
  await divider.trigger("pointerdown", { pointerId, button: 0 });
  await divider.trigger("pointermove", { pointerId, clientX: 98 });
  await divider.trigger("pointerup", { pointerId });
  await wrapper.get('button[aria-label="展开代码窗格"]').trigger("click");
  expect(wrapper.get('[role="separator"]').attributes("aria-valuenow")).toBe("75");
});
