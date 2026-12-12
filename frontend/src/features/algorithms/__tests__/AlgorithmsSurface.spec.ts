import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import AlgorithmsSurface from "../AlgorithmsSurface.vue";
import type { AlgorithmModule } from "../model";

function module(id: string, status: AlgorithmModule["status"]): AlgorithmModule {
  return {
    id,
    name: id,
    path: `code/${id}.py`,
    summary: `${id} summary`,
    status,
    theoryTitle: null,
    size: 10,
    lineCount: 5,
    error: null,
    missing: [],
    interfaces: [],
    theory: [],
    validation: [],
  } as unknown as AlgorithmModule;
}

const modules = [module("linked-mod", "linked"), module("pending-mod", "pending")];

function mountSurface(selectedId: string) {
  return mount(AlgorithmsSurface, {
    props: {
      state: {
        loading: false,
        error: null,
        index: {
          modules,
          counts: { modules: 2, linked: 1, partial: 0, pending: 1, unreadable: 0, unregistered: 0 },
          unregistered: [],
          unregisteredTotal: 0,
          truncatedFiles: 0,
          notices: [],
        },
      },
      selectedId,
    },
  });
}

describe("AlgorithmsSurface filter/selection consistency", () => {
  it("hides the detail and its jumps when the filter excludes the selection", async () => {
    const wrapper = mountSurface("linked-mod");
    expect(wrapper.get(".module-detail").text()).toContain("linked-mod");
    await wrapper.findAll(".status-filters button")[2].trigger("click");
    expect(wrapper.findAll(".module-item")).toHaveLength(1);
    expect(wrapper.get(".module-detail").text()).not.toContain("linked-mod");
    expect(wrapper.findAll(".module-detail button.path-link")).toHaveLength(0);
  });

  it("shows an empty state with a reset action when nothing matches", async () => {
    const wrapper = mountSurface("linked-mod");
    await wrapper.get('input[aria-label="搜索算法模块"]').setValue("no-such-module");
    expect(wrapper.findAll(".module-item")).toHaveLength(0);
    expect(wrapper.get(".module-detail").text()).not.toContain("linked-mod");
    const reset = wrapper.findAll(".module-detail button").find((b) => b.text().includes("清除"));
    expect(reset).toBeTruthy();
    await reset!.trigger("click");
    expect(wrapper.findAll(".module-item").length).toBeGreaterThan(0);
    expect(wrapper.get(".module-detail").text()).toContain("linked-mod");
  });

  it("auto-select respects the active filter when the index reloads", async () => {
    const wrapper = mountSurface("missing-module");
    await wrapper.findAll(".status-filters button")[2].trigger("click");
    await wrapper.setProps({
      state: {
        loading: false,
        error: null,
        index: {
          modules: [...modules],
          counts: { modules: 2, linked: 1, partial: 0, pending: 1, unreadable: 0, unregistered: 0 },
          unregistered: [],
          unregisteredTotal: 0,
          truncatedFiles: 0,
          notices: [],
        },
      },
    });
    await new Promise((r) => setTimeout(r, 0));
    const emitted = wrapper.emitted("select");
    expect(emitted?.at(-1)).toEqual(["pending-mod"]);
  });
});
