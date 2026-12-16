import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { reactive } from "vue";
import GlobalSearch from "../GlobalSearch.vue";
import { NavigationKey } from "../../composables/useNavigation";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";
import type { Bridge, TheoryLinksView } from "../../lib/types";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

function links(label: string): TheoryLinksView {
  return {
    path: "theory/links.yaml",
    exists: true,
    hash: "sha256:0",
    warnings: [],
    file: {
      regions: [
        {
          id: `reg_${label}`,
          theory: { path: "theory/ddpm.md", start: { text: label } },
          label,
          summary: label,
          muted: false,
        },
      ],
      links: [],
    },
  } as unknown as TheoryLinksView;
}

enableAutoUnmount(afterEach);

function mountSearch() {
  const navigation = {
    openTheory: vi.fn(),
    openExperiment: vi.fn(),
    openCode: vi.fn(),
  };
  const workspace = reactive({
    state: {
      tree: {
        truncated: false,
        entries: [
          { path: "code/ddpm.py", kind: "file", size: 10 },
          { path: "papers/ddpm.pdf", kind: "file", size: 10 },
          { path: "theory/ddpm.md", kind: "file", size: 10 },
        ],
      },
    },
  });
  const bridge = {
    searchProject: vi.fn(async (query: string) =>
      query.toLowerCase().includes("solve")
        ? [{ path: "code/ddpm.py", line: 3, text: "def solve():" }]
        : [],
    ),
    loadTheoryLinks: vi.fn(async () => ({
      file: {
        regions: [
          {
            id: "reg_training",
            theory: { path: "theory/ddpm.md", start: { text: "The network predicts the noise" } },
            label: "训练目标",
            summary: "把 ELBO 化简为噪声预测的 MSE。",
            muted: false,
          },
        ],
        links: [],
      },
    })),
  };
  const wrapper = mount(GlobalSearch, {
    props: { open: true },
    global: {
      provide: {
        [WorkspaceKey]: workspace,
        [NavigationKey]: navigation,
        [BridgeKey]: bridge,
      },
    },
  });
  return { wrapper, navigation, bridge, workspace };
}

describe("GlobalSearch paper PDFs", () => {
  it("lists a paper PDF and labels it as a paper", async () => {
    const { wrapper } = mountSearch();
    await wrapper.get("input").setValue("ddpm.pdf");
    const results = wrapper.findAll(".search-result");
    expect(results).toHaveLength(1);
    expect(results[0].text()).toContain("papers/ddpm.pdf");
    expect(results[0].text()).toContain("论文");
  });

  it("opens a PDF through theory navigation", async () => {
    const { wrapper, navigation } = mountSearch();
    await wrapper.get("input").setValue("ddpm.pdf");
    await wrapper.findAll(".search-result")[0].trigger("click");
    expect(navigation.openTheory).toHaveBeenCalledWith("papers/ddpm.pdf");
    expect(navigation.openCode).not.toHaveBeenCalled();
  });

  it("finds a region by label and asks the theory panel to focus it", async () => {
    const { wrapper, navigation } = mountSearch();
    await flushPromises();
    const events: CustomEvent[] = [];
    const listener = (event: Event) => events.push(event as CustomEvent);
    window.addEventListener("heron-focus-region", listener);
    await wrapper.get("input").setValue("训练目标");
    const results = wrapper.findAll(".search-result");
    expect(results[0].text()).toContain("训练目标");
    expect(results[0].text()).toContain("区域");
    await results[0].trigger("click");
    window.removeEventListener("heron-focus-region", listener);
    expect(navigation.openTheory).toHaveBeenCalledWith("theory/ddpm.md");
    expect(events[0]?.detail).toEqual({
      path: "theory/ddpm.md",
      regionId: "reg_training",
    });
  });

  it("finds project content and opens the file at the hit line", async () => {
    const { wrapper, navigation } = mountSearch();
    await wrapper.get("input").setValue("solve");
    await new Promise((resolve) => setTimeout(resolve, 250));
    const results = wrapper.findAll(".search-result");
    expect(results[0].text()).toContain("code/ddpm.py:3");
    expect(results[0].text()).toContain("内容");
    await results[0].trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith("code/ddpm.py", 3);
  });

  it("does not open a result while a Chinese IME commits Enter", async () => {
    const { wrapper, navigation } = mountSearch();
    await wrapper.get("input").setValue("solve");
    await new Promise((resolve) => setTimeout(resolve, 300));
    expect(wrapper.findAll(".search-result")).toHaveLength(1);
    const dialog = wrapper.get(".search-dialog");
    await dialog.trigger("keydown", { key: "Enter", isComposing: true });
    const composing = new KeyboardEvent("keydown", {
      key: "Enter",
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(composing, "keyCode", { value: 229 });
    dialog.element.dispatchEvent(composing);
    expect(navigation.openCode).not.toHaveBeenCalled();

    await dialog.trigger("keydown", { key: "Enter" });
    expect(navigation.openCode).toHaveBeenCalledWith("code/ddpm.py", 3);
  });

  it("keeps the first explicitly chosen file when code matches arrive above it", async () => {
    const { wrapper, bridge, navigation } = mountSearch();
    const hit = deferred<{ path: string; line: number; text: string }[]>();
    bridge.searchProject.mockReturnValueOnce(hit.promise);
    const input = wrapper.get("input");
    await input.setValue("ddpm");
    await input.trigger("keydown", {key:"ArrowDown"});
    await input.trigger("keydown", {key:"ArrowUp"});
    const before = wrapper.get("[aria-selected=true]").text();
    await vi.waitFor(() => expect(bridge.searchProject).toHaveBeenCalledWith("ddpm",40));
    hit.resolve([{ path:"code/ddpm.py", line:33, text:"class DDPM:" }]);
    await flushPromises();
    expect(wrapper.get("[aria-selected=true]").text()).toBe(before);
    expect(input.attributes("aria-activedescendant")).toBe("project-option-1");
    await input.trigger("keydown", {key:"Enter"});
    expect(navigation.openCode).toHaveBeenCalledWith("code/ddpm.py");
  });

  it("drops old hits while a new query is waiting and keeps experiments out of the desk", async () => {
    const { wrapper, navigation, bridge, workspace } = mountSearch();
    workspace.state.tree.entries.push({ path:"experiments/solve.py", kind:"file", size:10 });
    bridge.searchProject.mockResolvedValueOnce([
      { path:"experiments/solve.py", line:2, text:"def solve():" },
      { path:"code/ddpm.py", line:3, text:"def solve():" },
    ]);
    const input = wrapper.get("input");
    await input.setValue("solve");
    await vi.waitFor(() => expect(wrapper.text()).toContain("code/ddpm.py:3"));
    expect(wrapper.text()).not.toContain("experiments/");
    await input.setValue("unrelated");
    await input.trigger("keydown", {key:"Enter"});
    expect(wrapper.findAll(".search-result")).toHaveLength(0);
    expect(navigation.openCode).not.toHaveBeenCalled();
    expect(wrapper.emitted("close")).toBeUndefined();
  });

  it("discards a region load that resolves after the project switched", async () => {
    const navigation = {
      openTheory: vi.fn(),
      openExperiment: vi.fn(),
      openCode: vi.fn(),
    };
    const workspace = reactive({
      state: {
        project: { root: "/work/a" },
        tree: { truncated: false, entries: [] },
      },
    });
    const first = deferred<TheoryLinksView>();
    const second = deferred<TheoryLinksView>();
    const loads = [first.promise, second.promise];
    const loadTheoryLinks = vi.fn(() => loads.shift()!);
    const bridge = {
      loadTheoryLinks,
      searchProject: vi.fn(async () => []),
    } as unknown as Bridge;
    const wrapper = mount(GlobalSearch, {
      props: { open: true },
      global: {
        provide: {
          [WorkspaceKey]: workspace,
          [NavigationKey]: navigation,
          [BridgeKey]: bridge,
        },
      },
    });
    await flushPromises();
    expect(loadTheoryLinks).toHaveBeenCalledTimes(1);

    // The dialog stays mounted at the app root; switching projects starts a
    // second registry read while the first one is still pending.
    workspace.state.project = { root: "/work/b" };
    await flushPromises();
    expect(loadTheoryLinks).toHaveBeenCalledTimes(2);

    second.resolve(links("B region"));
    await flushPromises();
    await wrapper.get("input").setValue("region");
    expect(wrapper.findAll(".search-result")[0].text()).toContain("B region");

    // The old project's read resolves last and must not replace B's regions.
    first.resolve(links("A region"));
    await flushPromises();
    expect(wrapper.findAll(".search-result")[0].text()).toContain("B region");
    expect(wrapper.text()).not.toContain("A region");
  });
});

describe("GlobalSearch quick open on large repositories", () => {
  it("uses the disk path index for a deep file instead of the truncated project tree", async () => {
    const navigation = { openTheory: vi.fn(), openExperiment: vi.fn(), openCode: vi.fn() };
    const workspace = reactive({
      state: { project: { root: "/work/vllm" }, tree: { entries: [], truncated: true } },
    });
    const bridge = {
      searchProjectPaths: vi.fn(async () => ({
        entries: [{
          path: "vllm/v1/attention/backends/flash.py",
          kind: "file",
          size: 100,
        }],
        scanned: 2841,
        truncated: false,
      })),
    };
    const wrapper = mount(GlobalSearch, {
      props: { open: true, mode: "files" },
      global: {
        provide: {
          [WorkspaceKey]: workspace,
          [NavigationKey]: navigation,
          [BridgeKey]: bridge,
        },
      },
    });
    await wrapper.get("input").setValue("flash");
    await new Promise((resolve) => setTimeout(resolve, 190));
    await flushPromises();
    expect(bridge.searchProjectPaths).toHaveBeenCalledWith("flash", null, 80);
    expect(wrapper.text()).toContain("vllm/v1/attention/backends/flash.py");
    await wrapper.get(".search-result").trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith("vllm/v1/attention/backends/flash.py");
  });

  it("filters the current source's declarations and jumps to the exact line", async () => {
    const navigation = { openTheory: vi.fn(), openExperiment: vi.fn(), openCode: vi.fn() };
    const workspace = reactive({
      state: {
        project: { root: "/work/vllm" },
        selectedPath: "vllm/attention/layer.py",
        fileLoading: false,
        file: {
          path: "vllm/attention/layer.py",
          content: "class Attention:\n    def forward(self):\n        pass\n\ndef build():\n    pass\n",
        },
        tree: { entries: [], truncated: false },
      },
    });
    const wrapper = mount(GlobalSearch, {
      props: { open: true, mode: "symbols" },
      global: {
        provide: {
          [WorkspaceKey]: workspace,
          [NavigationKey]: navigation,
          [BridgeKey]: {},
        },
      },
    });
    expect(wrapper.text()).toContain("当前文件");
    await wrapper.get("input").setValue("Attention.forward");
    const result = wrapper.findAll(".search-result");
    expect(result).toHaveLength(1);
    expect(result[0].text()).toContain("Attention.forward");
    expect(result[0].text()).toContain("方法");
    await result[0].trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith("vllm/attention/layer.py", 2);
  });
});
