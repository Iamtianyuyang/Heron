import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { nextTick, reactive, ref } from "vue";
import SourceTree from "../SourceTree.vue";
import { NavigationKey } from "../../../composables/useNavigation";
import { WorkspaceKey } from "../../../composables/useWorkspace";
import { BridgeKey } from "../../../lib/bridge";
import type { ProjectDirectory } from "../../../lib/types";

enableAutoUnmount(afterEach);

function page(path: string, entries: { path: string; kind: "dir" | "file" }[]): ProjectDirectory {
  return {
    path,
    entries: entries.map((entry) => ({ ...entry, size: entry.kind === "file" ? 42 : null })),
    offset: 0,
    total: entries.length,
    hasMore: false,
    truncated: false,
  };
}

function mountTree(overrides?: Record<string, ProjectDirectory>) {
  const directories: Record<string, ProjectDirectory> = overrides ?? {
    "": page("", [{ path: "src", kind: "dir" }]),
    src: page("src", [{ path: "src/models", kind: "dir" }]),
    "src/models": page("src/models", [
      { path: "src/models/attention.py", kind: "file" },
      { path: "src/models/transformer.py", kind: "file" },
    ]),
  };
  const getProjectDirectory = vi.fn(async (path: string) => directories[path]);
  const searchProjectPaths = vi.fn(async () => ({
    entries: [{ path: "vllm/v1/attention/backends/flash.py", kind: "file" as const, size: 50 }],
    scanned: 2841,
    truncated: false,
  }));
  const workspace = reactive({
    state: {
      project: { root: "/work/repo" },
      tree: { entries: [], truncated: false },
      selectedPath: null as string | null,
      theoryPath: null,
      experimentPath: null,
      fileError: null,
      theoryError: null,
      experimentError: null,
      treeLoading: false,
      busy: false,
    },
  });
  const navigation = {
    view: ref("workspace"),
    openCode: vi.fn(),
    openTheory: vi.fn(),
    openExperiment: vi.fn(),
  };
  const wrapper = mount(SourceTree, {
    global: {
      provide: {
        [WorkspaceKey]: workspace,
        [NavigationKey]: navigation,
        [BridgeKey]: { getProjectDirectory, searchProjectPaths, copyText: vi.fn(async () => {}) },
      },
    },
  });
  return { wrapper, workspace, navigation, getProjectDirectory, searchProjectPaths };
}

describe("lazy source explorer", () => {
  it("opens dotfiles and extensionless files and expands hidden folders level by level", async () => {
    const { wrapper, navigation } = mountTree({
      "": page("", [
        { path: ".github", kind: "dir" },
        { path: ".gitignore", kind: "file" },
        { path: "Dockerfile", kind: "file" },
        { path: "code", kind: "dir" },
      ]),
      ".github": page(".github", [{ path: ".github/workflows", kind: "dir" }]),
      ".github/workflows": page(".github/workflows", [
        { path: ".github/workflows/ci.yml", kind: "file" },
      ]),
    });
    await flushPromises();
    expect(wrapper.findAll(".deep-row").map((node) => node.attributes("data-path"))).toEqual([
      ".github",
      "code",
      ".gitignore",
      "Dockerfile",
    ]);
    await wrapper.get('[data-path=".gitignore"]').trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith(".gitignore");
    await wrapper.get('[data-path="Dockerfile"]').trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith("Dockerfile");

    await wrapper.get('[data-path=".github"]').trigger("click");
    await flushPromises();
    await wrapper.get('[data-path=".github/workflows"]').trigger("click");
    await flushPromises();
    await wrapper.get('[data-path=".github/workflows/ci.yml"]').trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith(".github/workflows/ci.yml");
    expect(wrapper.find('[data-path=".github"]').classes()).toContain("is-open");
  });

  it("loads folders lazily when expanded and collapses them with click or keyboard", async () => {
    const { wrapper, getProjectDirectory } = mountTree();
    await flushPromises();
    expect(getProjectDirectory).toHaveBeenCalledTimes(1);
    expect(getProjectDirectory).toHaveBeenCalledWith("", 0, 1000);
    expect(wrapper.findAll(".deep-row").map((node) => node.attributes("data-path"))).toEqual(["src"]);

    await wrapper.get('[data-path="src"]').trigger("click");
    await flushPromises();
    expect(getProjectDirectory).toHaveBeenCalledWith("src", 0, 1000);
    expect(wrapper.findAll(".deep-row").map((node) => node.attributes("data-path"))).toEqual([
      "src",
      "src/models",
    ]);

    await wrapper.get('[data-path="src/models"]').trigger("click");
    await flushPromises();
    expect(wrapper.findAll(".deep-row")).toHaveLength(4);
    await wrapper.get('[data-path="src/models/attention.py"]').trigger("click");
    expect(wrapper.find('[data-path="src/models/attention.py"]').classes()).toContain("is-active");

    await wrapper.get(".deep-twist").trigger("click");
    await flushPromises();
    expect(wrapper.findAll(".deep-row")).toHaveLength(1);
  });

  it("supports standard tree keyboard navigation with roving tabindex", async () => {
    const { wrapper, navigation } = mountTree({
      "": page("", [
        { path: "src", kind: "dir" },
        { path: "README", kind: "file" },
      ]),
      src: page("src", [{ path: "src/a.py", kind: "file" }]),
    });
    await flushPromises();
    const tree = wrapper.get(".deep-tree");
    expect(wrapper.findAll(".deep-row[tabindex='0']")).toHaveLength(1);
    await wrapper.get('[data-path="src"]').trigger("focus");
    await tree.trigger("keydown", { key: "ArrowRight" });
    await flushPromises();
    await tree.trigger("keydown", { key: "ArrowDown" });
    await nextTick();
    expect(wrapper.get('[data-path="src/a.py"]').attributes("tabindex")).toBe("0");
    await tree.trigger("keydown", { key: "Enter" });
    await flushPromises();
    expect(navigation.openCode).toHaveBeenCalledWith("src/a.py");
  });

  it("does not preload folders outside the expanded tree", async () => {
    const names = Array.from({ length: 100 }, (_, index) => `d${String(index).padStart(3, "0")}`);
    const fixtures: Record<string, ProjectDirectory> = {
      "": page("", names.map((path) => ({ path, kind: "dir" as const }))),
    };
    for (const path of names) {
      fixtures[path] = page(path, [{ path: `${path}/file.py`, kind: "file" }]);
    }
    const { wrapper, getProjectDirectory } = mountTree(fixtures);
    await flushPromises();
    expect(getProjectDirectory).toHaveBeenCalledTimes(1);
    expect(getProjectDirectory).not.toHaveBeenCalledWith("d099", 0, 1000);
    expect(wrapper.get(".explorer-count").text()).toBe("100");

    await wrapper.get('[data-path="d000"]').trigger("click");
    await flushPromises();
    expect(getProjectDirectory).toHaveBeenCalledWith("d000", 0, 1000);
    expect(wrapper.find('[data-path="d000/file.py"]').exists()).toBe(true);
    expect(getProjectDirectory).not.toHaveBeenCalledWith("d001", 0, 1000);
  });

  it("reveals the selected file by expanding its ancestor folders", async () => {
    const { wrapper, workspace, getProjectDirectory } = mountTree();
    await flushPromises();
    workspace.state.selectedPath = "src/models/attention.py";
    await flushPromises();
    await vi.waitFor(() => {
      expect(getProjectDirectory).toHaveBeenCalledWith("src", 0, 1000);
      expect(getProjectDirectory).toHaveBeenCalledWith("src/models", 0, 1000);
      expect(wrapper.find('[data-path="src/models/attention.py"]').exists()).toBe(true);
    });
    expect(wrapper.get(".deep-row.is-selected").attributes("data-path")).toBe("src/models/attention.py");
  });

  it("searches files on disk with a debounce and opens a deep result directly", async () => {
    const { wrapper, navigation, searchProjectPaths } = mountTree();
    await flushPromises();
    await wrapper.get('input[type="search"]').setValue("flash");
    await new Promise((resolve) => setTimeout(resolve, 170));
    await flushPromises();
    expect(searchProjectPaths).toHaveBeenCalledWith("flash", null, 80);
    expect(wrapper.get(".deep-search-hit").text()).toContain("flash.py");
    await wrapper.get(".deep-search-hit").trigger("click");
    expect(navigation.openCode).toHaveBeenCalledWith("vllm/v1/attention/backends/flash.py");
  });

  it("offers folder expand, refresh and copy actions on right click", async () => {
    const { wrapper } = mountTree();
    await flushPromises();
    await wrapper.get('[data-path="src"]').trigger("contextmenu", { clientX: 24, clientY: 32 });
    await nextTick();
    const menu = document.body.querySelector<HTMLElement>('[role="menu"]');
    expect(menu?.textContent).toContain("展开文件夹");
    expect(menu?.textContent).toContain("刷新文件夹");
    expect(menu?.textContent).toContain("复制项目路径");
    const expand = [...(menu?.querySelectorAll<HTMLButtonElement>("button") ?? [])]
      .find((node) => node.textContent?.includes("展开文件夹"));
    expand?.click();
    await flushPromises();
    expect(wrapper.find('[data-path="src/models"]').exists()).toBe(true);
    document.body.innerHTML = "";
  });
});
