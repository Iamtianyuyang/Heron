import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { reactive } from "vue";
import GlobalSearch from "../GlobalSearch.vue";
import { NavigationKey } from "../../composables/useNavigation";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";
import type { Bridge, CodeMemoryOutline } from "../../lib/types";

enableAutoUnmount(afterEach);

describe("GlobalSearch symbol mode with codebase-memory-mcp", () => {
  it("lists C/C++ declarations from the external outline and opens the selected line", async () => {
    const path = "code/csrc/flash_attn/src/flash_fwd_kernel.h";
    const outline: CodeMemoryOutline = {
      symbols: [
        {
          name: "compute_attn_1rowblock",
          kind: "function",
          line: 56,
          endLine: 503,
          depth: 0,
          parent: null,
        },
      ],
      truncated: false,
    };
    const workspace = reactive({
      state: {
        project: { root: "C:/work/project" },
        selectedPath: path,
        file: {
          path,
          content: Array.from({ length: 60 }, (_, index) =>
            index === 55 ? "__device__ void compute_attn_1rowblock() {}" : "// kernel",
          ).join("\n"),
        },
        fileLoading: false,
        tree: { truncated: false, entries: [] },
      },
    });
    const navigation = { openCode: vi.fn(), openTheory: vi.fn(), openExperiment: vi.fn() };
    const codeMemoryOutline = vi.fn(async () => outline);
    const bridge = { codeMemoryOutline } as unknown as Bridge;
    const wrapper = mount(GlobalSearch, {
      props: { open: true, mode: "symbols" },
      global: {
        provide: {
          [WorkspaceKey]: workspace,
          [NavigationKey]: navigation,
          [BridgeKey]: bridge,
        },
      },
    });
    await flushPromises();
    await wrapper.get("input").setValue("compute_attn");
    expect(codeMemoryOutline).toHaveBeenCalledWith(path);
    const results = wrapper.findAll(".search-result");
    expect(results).toHaveLength(1);
    expect(results[0].text()).toContain("compute_attn_1rowblock");
    expect(results[0].text()).toContain("函数");
    await results[0].trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith(path, 56);
  });
});
