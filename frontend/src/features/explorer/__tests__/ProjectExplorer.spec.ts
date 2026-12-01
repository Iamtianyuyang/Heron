import { nextTick, reactive } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, mount } from "@vue/test-utils";
import ProjectExplorer from "../ProjectExplorer.vue";
import {
  WorkspaceKey,
  type WorkspaceApi,
  type WorkspaceState,
} from "../../../composables/useWorkspace";
import {
  NavigationKey,
  createNavigation,
} from "../../../composables/useNavigation";
import { BridgeKey } from "../../../lib/bridge";
import type {
  Bridge,
  ProjectInfo,
  ProjectTree,
} from "../../../lib/types";

enableAutoUnmount(afterEach);

afterEach(() => {
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

const project: ProjectInfo = {
  name: "Context menu project",
  description: null,
  root: "C:\\research\\context-menu",
  branch: null,
  revision: null,
  dirty: false,
  missingDirs: [],
  codeRoots: ["code"],
};

const tree: ProjectTree = {
  entries: [
    { path: "code", kind: "dir", size: null },
    { path: "code/model.py", kind: "file", size: 120 },
    { path: "data", kind: "dir", size: null },
    { path: "data/weights.bin", kind: "file", size: 2048 },
    { path: "theory", kind: "dir", size: null },
    { path: "theory/ddpm.md", kind: "file", size: 320 },
  ],
  truncated: false,
};

function baseState(overrides: Partial<WorkspaceState> = {}): WorkspaceState {
  return {
    booting: false,
    project,
    recent: [],
    recentLoading: false,
    tree,
    treeLoading: false,
    busy: false,
    error: null,
    selectedPath: "code/model.py",
    openPaths: [],
    file: null,
    fileLoading: false,
    fileError: null,
    activeLine: 1,
    codeSelection: null,
    theoryPaths: ["theory/ddpm.md"],
    theoryPath: null,
    theoryFile: null,
    theoryBinary: null,
    theoryLoading: false,
    theoryError: null,
    experimentPaths: [],
    experimentPath: null,
    experimentFile: null,
    experimentLoading: false,
    experimentError: null,
    ...overrides,
  };
}

function createWorkspace(state: WorkspaceState): WorkspaceApi {
  return {
    state: reactive(state),
    mode: "tauri",
    boot: vi.fn().mockResolvedValue(undefined),
    openDialog: vi.fn().mockResolvedValue(undefined),
    openRecent: vi.fn().mockResolvedValue(undefined),
    createProject: vi.fn().mockResolvedValue(undefined),
    createProjectAt: vi.fn().mockResolvedValue(undefined),
    importProject: vi.fn().mockResolvedValue(undefined),
    importProjectAt: vi.fn().mockResolvedValue(undefined),
    closeProject: vi.fn().mockResolvedValue(undefined),
    refresh: vi.fn().mockResolvedValue(undefined),
    selectCode: vi.fn(),
    reloadCode: vi.fn().mockResolvedValue(undefined),
    closeCode: vi.fn(),
    selectTheory: vi.fn(),
    selectExperiment: vi.fn(),
    setActiveLine: vi.fn(),
    setCodeSelection: vi.fn(),
    clearError: vi.fn(),
  };
}

function mountExplorer(state: WorkspaceState = baseState()) {
  const workspace = createWorkspace(state);
  const navigation = createNavigation(workspace);
  const bridge = {
    mode: "tauri",
    copyText: vi.fn().mockResolvedValue(undefined),
  } as unknown as Bridge;
  const wrapper = mount(ProjectExplorer, {
    attachTo: document.body,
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

function menuElement(): HTMLElement | null {
  return document.querySelector<HTMLElement>('[role="menu"]');
}

function menuItems(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
}

function itemByLabel(label: string): HTMLElement {
  const item = menuItems().find(
    (candidate) =>
      candidate.querySelector(".context-menu-label")?.textContent === label,
  );
  if (!item) {
    throw new Error(`menu item not found: ${label}`);
  }
  return item;
}

function labels(): string[] {
  return menuItems().map(
    (item) => item.querySelector(".context-menu-label")?.textContent ?? "",
  );
}

async function settle(): Promise<void> {
  await nextTick();
  await nextTick();
}

function openContextMenu(
  wrapper: ReturnType<typeof mountExplorer>["wrapper"],
  selector: string,
  position: { x: number; y: number } = { x: 40, y: 50 },
): void {
  const target = wrapper.get(selector).element;
  target.dispatchEvent(
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: position.x,
      clientY: position.y,
    }),
  );
}

describe("ProjectExplorer context menus", () => {
  it("opens a file menu without opening the file and runs the captured path", async () => {
    const { wrapper, workspace } = mountExplorer();
    await settle();

    openContextMenu(wrapper, '[data-path="code/model.py"]');
    await settle();

    expect(workspace.selectCode).not.toHaveBeenCalled();
    expect(menuElement()?.getAttribute("aria-label")).toContain("model.py");
    expect(labels()).toEqual(["打开", "复制项目路径"]);
    expect(document.activeElement).toBe(itemByLabel("打开"));

    itemByLabel("打开").click();
    await settle();
    expect(workspace.selectCode).toHaveBeenCalledWith("code/model.py");
    expect(menuElement()).toBeNull();
  });

  it("disables opening a non-previewable file and explains why", async () => {
    const { wrapper, workspace } = mountExplorer();
    await settle();
    await wrapper.get('[data-path="data"]').trigger("click");
    await settle();

    openContextMenu(wrapper, '[data-path="data/weights.bin"]');
    await settle();

    const open = itemByLabel("打开");
    expect(open.getAttribute("aria-disabled")).toBe("true");
    const reason = document.getElementById(
      open.getAttribute("aria-describedby") ?? "",
    );
    expect(reason?.textContent).toContain("不是可预览的文本文件");

    open.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await nextTick();
    expect(workspace.selectCode).not.toHaveBeenCalled();
    expect(menuElement()).not.toBeNull();
  });

  it("copies the project-relative path", async () => {
    const { wrapper, bridge } = mountExplorer();
    await settle();

    openContextMenu(wrapper, '[data-path="code/model.py"]');
    await settle();
    itemByLabel("复制项目路径").click();
    await settle();

    expect(bridge.copyText).toHaveBeenCalledWith("code/model.py");
    expect(wrapper.get(".explorer-foot").text()).toContain(
      "已复制项目路径：code/model.py",
    );
  });

  it("expands and collapses a directory from its context menu", async () => {
    const { wrapper } = mountExplorer();
    await settle();

    openContextMenu(wrapper, '[data-path="theory"]');
    await settle();
    expect(labels()).toEqual(["展开", "复制路径", "刷新"]);
    itemByLabel("展开").click();
    await settle();
    expect(wrapper.get('[data-path="theory"]').attributes("aria-expanded")).toBe(
      "true",
    );

    openContextMenu(wrapper, '[data-path="theory"]');
    await settle();
    expect(labels()).toEqual(["收起", "复制路径", "刷新"]);
    itemByLabel("收起").click();
    await settle();
    expect(wrapper.get('[data-path="theory"]').attributes("aria-expanded")).toBe(
      "false",
    );
  });

  it("disables refresh while the tree is loading", async () => {
    const { wrapper, workspace } = mountExplorer(
      baseState({ treeLoading: true }),
    );
    await settle();

    openContextMenu(wrapper, '[data-path="theory"]');
    await settle();
    const refresh = itemByLabel("刷新");
    expect(refresh.getAttribute("aria-disabled")).toBe("true");
    expect(
      document.getElementById(refresh.getAttribute("aria-describedby") ?? "")
        ?.textContent,
    ).toContain("正在读取项目资源");
    refresh.click();
    await settle();
    expect(workspace.refresh).not.toHaveBeenCalled();
  });

  it("offers retry after a tree read failure", async () => {
    const { wrapper, workspace } = mountExplorer(
      baseState({ tree: null, error: "项目资源读取失败" }),
    );
    await settle();

    openContextMenu(wrapper, ".explorer-message.is-error");
    await settle();
    expect(labels()).toEqual(["重试"]);
    itemByLabel("重试").click();
    await settle();
    expect(workspace.refresh).toHaveBeenCalledTimes(1);
  });

  it("shows only a disabled refresh item while the initial tree loads", async () => {
    const { wrapper, workspace } = mountExplorer(
      baseState({ tree: null, treeLoading: true }),
    );
    await settle();

    openContextMenu(wrapper, ".explorer-skeleton");
    await settle();
    expect(labels()).toEqual(["刷新"]);
    expect(itemByLabel("刷新").getAttribute("aria-disabled")).toBe("true");
    itemByLabel("刷新").click();
    await settle();
    expect(workspace.refresh).not.toHaveBeenCalled();
  });

  it("offers clear-search and refresh when a search has no results", async () => {
    const { wrapper, workspace } = mountExplorer();
    await settle();
    const input = wrapper.get('input[type="search"]');
    await input.setValue("no-such-file");
    await settle();

    expect(wrapper.get(".explorer-message").text()).toContain("没有匹配");
    openContextMenu(wrapper, ".explorer-message");
    await settle();
    expect(labels()).toEqual(["清除搜索", "刷新"]);
    itemByLabel("清除搜索").click();
    await settle();

    expect((input.element as HTMLInputElement).value).toBe("");
    expect(workspace.refresh).not.toHaveBeenCalled();
  });

  it("offers refresh from an empty directory row", async () => {
    const { wrapper, workspace } = mountExplorer(
      baseState({
        tree: {
          entries: [{ path: "empty", kind: "dir", size: null }],
          truncated: false,
        },
        selectedPath: null,
      }),
    );
    await settle();

    openContextMenu(wrapper, '[data-path="empty"]');
    await settle();
    itemByLabel("展开").click();
    await settle();
    expect(wrapper.find(".explorer-empty-row").exists()).toBe(true);

    openContextMenu(wrapper, ".explorer-empty-row");
    await settle();
    expect(labels()).toEqual(["刷新"]);
    itemByLabel("刷新").click();
    await settle();
    expect(workspace.refresh).toHaveBeenCalledTimes(1);
  });

  it("opens the active row menu at its rectangle with Shift+F10 and the Menu key", async () => {
    const { wrapper } = mountExplorer();
    await settle();
    const row = wrapper.get('[data-path="code/model.py"]');
    row.element.getBoundingClientRect = () =>
      ({
        x: 120,
        y: 80,
        top: 80,
        right: 300,
        bottom: 102,
        left: 120,
        width: 180,
        height: 22,
        toJSON: () => ({}),
      }) as DOMRect;
    (row.element as HTMLElement).focus();
    await nextTick();

    row.element.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "F10",
        shiftKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await settle();
    expect(menuElement()?.getAttribute("aria-label")).toContain("model.py");
    expect(document.activeElement).toBe(itemByLabel("打开"));
    expect(menuElement()?.style.left).toBe("120px");
    expect(menuElement()?.style.top).toBe("102px");

    menuElement()?.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    );
    await settle();

    row.element.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "ContextMenu",
        bubbles: true,
        cancelable: true,
      }),
    );
    await settle();
    expect(menuElement()).not.toBeNull();
  });

  it("does not hijack Shift+F10 on the clear-search button", async () => {
    const { wrapper } = mountExplorer();
    await settle();
    await wrapper.get('input[type="search"]').setValue("no-such-file");
    await settle();
    const clear = wrapper.get(".explorer-clear");
    (clear.element as HTMLElement).focus();

    clear.element.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "F10",
        shiftKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await settle();

    expect(menuElement()).toBeNull();
    expect(document.activeElement).toBe(clear.element);
  });

  it("does not hijack Shift+F10 on the error retry button", async () => {
    const { wrapper } = mountExplorer(
      baseState({ tree: null, error: "项目资源读取失败" }),
    );
    await settle();
    const retry = wrapper.get(".explorer-message.is-error button");
    (retry.element as HTMLElement).focus();

    retry.element.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "F10",
        shiftKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await settle();

    expect(menuElement()).toBeNull();
    expect(document.activeElement).toBe(retry.element);
  });

  it("restores the trigger when a background tree update closes the menu", async () => {
    const { wrapper, workspace } = mountExplorer();
    await settle();
    const row = wrapper.get('[data-path="code/model.py"]');
    openContextMenu(wrapper, '[data-path="code/model.py"]');
    await settle();
    expect(document.activeElement).toBe(itemByLabel("打开"));

    workspace.state.tree = {
      entries: [...tree.entries],
      truncated: false,
    };
    await settle();

    expect(menuElement()).toBeNull();
    expect(document.activeElement).toBe(row.element);
  });

  it("replaces an open menu when another row is right-clicked", async () => {
    const { wrapper } = mountExplorer();
    await settle();

    openContextMenu(wrapper, '[data-path="code/model.py"]');
    await settle();
    expect(labels()).toEqual(["打开", "复制项目路径"]);

    openContextMenu(wrapper, '[data-path="theory"]');
    await settle();
    expect(menuElement()?.getAttribute("aria-label")).toContain("theory");
    expect(labels()).toEqual(["展开", "复制路径", "刷新"]);
    expect(document.activeElement).toBe(itemByLabel("展开"));
  });
});
