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
  return { wrapper, navigation };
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
