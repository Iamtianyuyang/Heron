import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { nextTick, reactive } from "vue";
import CodeOutline from "../CodeOutline.vue";
import { NavigationKey } from "../../../composables/useNavigation";
import { WorkspaceKey } from "../../../composables/useWorkspace";
import { BridgeKey } from "../../../lib/bridge";
import type { Bridge, CodeMemoryOutline } from "../../../lib/types";

enableAutoUnmount(afterEach);

function mountOutline(options: {
  path?: string;
  content?: string;
  outline?: (path: string) => Promise<CodeMemoryOutline>;
}) {
  const path = options.path ?? "code/mha.py";
  const content = options.content ?? "class FlashSelfAttention:\n    def forward(self):\n        pass\n";
  const workspace = reactive({
    state: {
      project: { root: "C:/work/project" },
      selectedPath: path,
      file: { path, content },
      fileLoading: false,
      activeLine: 2,
    },
  });
  const navigation = { openCode: vi.fn() };
  const bridge = options.outline
    ? ({ codeMemoryOutline: vi.fn(options.outline) } as unknown as Bridge)
    : ({} as Bridge);
  const wrapper = mount(CodeOutline, {
    global: {
      provide: {
        [WorkspaceKey]: workspace,
        [NavigationKey]: navigation,
        [BridgeKey]: bridge,
      },
    },
  });
  return { wrapper, workspace, navigation, bridge };
}

describe("CodeOutline with codebase-memory-mcp", () => {
  it("renders the external outline, labels its source, and jumps to a line", async () => {
    const outline: CodeMemoryOutline = {
      symbols: [
        { name: "FlashSelfAttention", kind: "class", line: 1, endLine: 3, depth: 0, parent: null },
        { name: "forward", kind: "method", line: 2, endLine: 3, depth: 1, parent: "FlashSelfAttention" },
      ],
      truncated: false,
    };
    const { wrapper, navigation } = mountOutline({ outline: async () => outline });
    await flushPromises();
    expect(wrapper.get(".outline-source").text()).toContain("codebase-memory-mcp");
    expect(wrapper.get(".outline-file").text()).toContain("Python");
    expect(wrapper.findAll(".outline-row").map((row) => row.get(".outline-name").text())).toEqual([
      "FlashSelfAttention",
      "forward",
    ]);
    await wrapper.findAll(".outline-row")[1].trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith("code/mha.py", 2);
  });

  it("falls back to the local outline when the tool is missing", async () => {
    const { wrapper } = mountOutline({
      outline: async () => {
        throw new Error("未找到 codebase-memory-mcp。安装后会自动用于代码结构与代码定位。");
      },
    });
    await flushPromises();
    expect(wrapper.get(".outline-source").text()).toContain("未找到 codebase-memory-mcp");
    expect(wrapper.findAll(".outline-row").map((row) => row.get(".outline-name").text())).toEqual([
      "FlashSelfAttention",
      "forward",
    ]);
  });

  it("explains the C/C++ fallback when codebase-memory-mcp is unavailable", async () => {
    const { wrapper } = mountOutline({
      path: "code/csrc/kernel.cu",
      content: "__global__ void run() {}\n",
      outline: async () => {
        throw new Error("未找到 codebase-memory-mcp");
      },
    });
    await flushPromises();
    expect(wrapper.get(".outline-empty").text()).toContain("这个文件类型暂不生成结构树");
    expect(wrapper.get(".outline-empty").text()).toContain("C / C++ / CUDA");
  });

  it("ignores a late response for a previously selected file", async () => {
    let resolveFirst!: (value: CodeMemoryOutline) => void;
    const first = new Promise<CodeMemoryOutline>((resolve) => { resolveFirst = resolve; });
    const second: CodeMemoryOutline = {
      symbols: [{ name: "second_fn", kind: "function", line: 1, endLine: 2, depth: 0, parent: null }],
      truncated: false,
    };
    const { wrapper, workspace } = mountOutline({
      outline: (path) => (path === "code/mha.py" ? first : Promise.resolve(second)),
    });
    workspace.state.selectedPath = "code/second.py";
    workspace.state.file = { path: "code/second.py", content: "def second_fn():\n    pass\n" };
    resolveFirst({
      symbols: [{ name: "stale_fn", kind: "function", line: 1, endLine: 1, depth: 0, parent: null }],
      truncated: false,
    });
    await flushPromises();
    expect(wrapper.findAll(".outline-row").map((row) => row.get(".outline-name").text())).toEqual([
      "second_fn",
    ]);
    expect(wrapper.get(".outline-source").text()).toContain("codebase-memory-mcp");
  });

  it("uses the live local outline for unsaved edits without another remote request", async () => {
    const outline: CodeMemoryOutline = {
      symbols: [{ name: "saved_only", kind: "function", line: 1, endLine: 2, depth: 0, parent: null }],
      truncated: false,
    };
    const { wrapper, workspace, bridge } = mountOutline({
      path: "code/demo.py",
      content: "def saved_only():\n    pass\n",
      outline: async () => outline,
    });
    await flushPromises();
    expect(wrapper.get(".outline-source").text()).toContain("codebase-memory-mcp");
    workspace.state.file.content = "def saved_only():\n    pass\n\ndef draft_only():\n    pass\n";
    await nextTick();
    expect(wrapper.findAll(".outline-row").map((row) => row.get(".outline-name").text())).toEqual([
      "saved_only",
      "draft_only",
    ]);
    expect(wrapper.get(".outline-source").text()).toBe("本地解析");
    expect((bridge as unknown as { codeMemoryOutline: ReturnType<typeof vi.fn> }).codeMemoryOutline).toHaveBeenCalledTimes(1);
    void workspace;
  });
});
