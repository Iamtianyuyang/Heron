import { flushPromises, shallowMount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import AgentTool from "../agent/AgentTool.vue";

vi.mock("../DiffViewer.vue", () => ({
  __isTeleport: false,
  default: { name: "DiffViewerStub", template: '<div class="diff-stub" />' },
}));

function sharedPathBlock() {
  return {
    type: "tool" as const,
    name: "edit",
    status: "changed" as const,
    decision: null,
    events: 2,
    notes: [],
    input: null,
    output: null,
    error: null,
    changes: [
      {
        path: "code/same.py",
        oldText: "old\n",
        newText: "first\n",
        applied: false,
        toolCallId: "call-one",
      },
      {
        path: "code/same.py",
        oldText: "old\n",
        newText: "second\n",
        applied: false,
        toolCallId: "call-two",
      },
    ],
  };
}

describe("AgentTool proposal identity", () => {
  it("does not mark a second proposal with the same path as applied", async () => {
    const applyChange = vi.fn(async (change: { path: string }) => ({
      path: change.path,
      created: false,
    }));
    const wrapper = shallowMount(AgentTool, {
      attachTo: document.body,
      props: { block: sharedPathBlock() as never, applyChange: applyChange as never },
    });
    await flushPromises();
    expect(wrapper.findAll(".agent-tool-tab")).toHaveLength(2);

    await wrapper.get(".agent-tool-change-foot button").trigger("click");
    await flushPromises();
    expect(applyChange).toHaveBeenCalledOnce();
    expect(wrapper.get(".agent-tool-change-foot").text()).toContain("已写入");

    await wrapper.findAll(".agent-tool-tab")[1].trigger("click");
    await flushPromises();
    expect(wrapper.get(".agent-tool-change-foot").text()).toContain("提议修改 · 未应用");
    expect(wrapper.get(".agent-tool-change-foot").get("button").text()).toContain("应用修改");
    wrapper.unmount();
  });
});
