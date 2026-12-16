import { nextTick, reactive } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, mount } from "@vue/test-utils";
import AppBar from "../AppBar.vue";
import logo from "../../../../assets/brand/icons/logo-128.png";
import {
  WorkspaceKey,
  type WorkspaceApi,
  type WorkspaceState,
} from "../../composables/useWorkspace";
import { NavigationKey, createNavigation } from "../../composables/useNavigation";
import type { ProjectInfo, RecentProject } from "../../lib/types";

enableAutoUnmount(afterEach);

afterEach(() => {
  document.body.innerHTML = "";
});

const project: ProjectInfo = {
  name: "DDPM 2D research example",
  description: null,
  root: "C:\\research\\ddpm-2d",
  branch: null,
  revision: null,
  dirty: false,
  missingDirs: [],
  codeRoots: [],
};

const currentRecent: RecentProject = {
  root: project.root,
  name: project.name,
  available: true,
};

const otherRecent: RecentProject = {
  root: "C:\\research\\ddpm-secondary",
  name: "DDPM 2D secondary workspace",
  available: true,
};

function baseState(): WorkspaceState {
  return {
    booting: false,
    project,
    recent: [currentRecent, otherRecent],
    recentLoading: false,
    tree: null,
    treeLoading: false,
    busy: false,
    error: null,
    selectedPath: null,
    openPaths: [],
    file: null,
    fileLoading: false,
    fileError: null,
    activeLine: 1,
    codeSelection: null,
    theoryPaths: [],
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
  };
}

function createWorkspace(state: WorkspaceState): WorkspaceApi {
  return {
    state: reactive(state),
    mode: "tauri",
    boot: vi.fn().mockResolvedValue(undefined),
    openDialog: vi.fn().mockResolvedValue(undefined),
    openRecent: vi.fn().mockResolvedValue(undefined),
    openExample: vi.fn().mockResolvedValue(undefined),
    createProject: vi.fn().mockResolvedValue(undefined),
    importProject: vi.fn().mockResolvedValue(undefined),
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

function mountAppBar(state: WorkspaceState = baseState()) {
  const workspace = createWorkspace(state);
  const navigation = createNavigation(workspace);
  const wrapper = mount(AppBar, {
    attachTo: document.body,
    global: {
      provide: {
        [WorkspaceKey]: workspace,
        [NavigationKey]: navigation,
      },
    },
  });
  return { wrapper, workspace, navigation };
}

async function openMenu(wrapper: ReturnType<typeof mountAppBar>["wrapper"]) {
  await wrapper.get("#project-switcher-button").trigger("click");
  await nextTick();
  await nextTick();
}

describe("AppBar project switcher", () => {
  it("uses the project-owned heron mark in the workspace", () => {
    const { wrapper } = mountAppBar();
    expect(wrapper.get(".brand-lockup img").attributes("src")).toBe(logo);
    expect(wrapper.findAll(".brand-lockup")).toHaveLength(1);
    expect(wrapper.findAll(".window-control")).toHaveLength(3);
    expect(wrapper.get('[aria-label="最小化窗口"]').attributes("title")).toBe("最小化");
    expect(wrapper.get('[aria-label="最大化窗口"]').attributes("title")).toBe("最大化");
    expect(wrapper.get('[aria-label="关闭窗口"]').attributes("title")).toBe("关闭");
  });

  it("names the current project and keeps only the reading actions", () => {
    const { wrapper } = mountAppBar();
    expect(wrapper.get(".project-switcher-name").text()).toBe(project.name);
    expect(wrapper.get(".project-switcher-path").text()).toBe(project.root);
    expect(wrapper.get(".desk-cards").text()).toBe("我的卡片");
    expect(wrapper.find(".primary-nav-item").exists()).toBe(false);
    expect(wrapper.text()).not.toMatch(/实验|算法|Agent/);
    expect(wrapper.find(".app-bar").text()).not.toContain("Heron / Project");
  });

  it("lists only other real recent projects and focuses the first menu action", async () => {
    const { wrapper } = mountAppBar();
    await openMenu(wrapper);
    const rows = wrapper.findAll(".project-menu-row");
    expect(rows).toHaveLength(1);
    expect(rows[0].text()).toContain(otherRecent.name);
    expect(rows[0].text()).toContain(otherRecent.root);
    expect(rows[0].text()).not.toContain(project.name);
    expect(document.activeElement?.textContent).toContain("打开其它项目");
  });

  it("supports arrow keys, Home/End, Escape, and restores trigger focus", async () => {
    const { wrapper } = mountAppBar();
    await openMenu(wrapper);
    const menu = wrapper.get("#project-menu");
    const trigger = wrapper.get("#project-switcher-button");

    await menu.trigger("keydown", { key: "ArrowDown" });
    expect(document.activeElement?.textContent).toContain(otherRecent.name);
    await menu.trigger("keydown", { key: "End" });
    expect(document.activeElement?.textContent).toContain("关闭项目");
    await menu.trigger("keydown", { key: "Home" });
    expect(document.activeElement?.textContent).toContain("打开其它项目");
    await menu.trigger("keydown", { key: "ArrowUp" });
    expect(document.activeElement?.textContent).toContain("关闭项目");

    await menu.trigger("keydown", { key: "Escape" });
    expect(wrapper.find("#project-menu").exists()).toBe(false);
    expect(document.activeElement).toBe(trigger.element);
  });

  it("keeps the menu keyboard-operable when focus returns to the trigger", async () => {
    const { wrapper } = mountAppBar();
    await openMenu(wrapper);
    const trigger = wrapper.get<HTMLButtonElement>("#project-switcher-button");
    trigger.element.focus();
    await trigger.trigger("keydown", { key: "ArrowDown" });
    expect(document.activeElement?.textContent).toContain("打开其它项目");

    trigger.element.focus();
    await trigger.trigger("keydown", { key: "Escape" });
    expect(wrapper.find("#project-menu").exists()).toBe(false);
    expect(document.activeElement).toBe(trigger.element);
  });

  it("switches to a recent project and restores focus to the trigger", async () => {
    const { wrapper, workspace } = mountAppBar();
    await openMenu(wrapper);
    await wrapper.get(".project-menu-row").trigger("click");
    expect(workspace.openRecent).toHaveBeenCalledWith(otherRecent.root);
    expect(wrapper.find("#project-menu").exists()).toBe(false);
    expect(document.activeElement).toBe(wrapper.get("#project-switcher-button").element);
  });

  it("closes on Tab and on an outside pointerdown", async () => {
    const { wrapper } = mountAppBar();
    await openMenu(wrapper);
    await wrapper.get("#project-menu").trigger("keydown", { key: "Tab" });
    expect(wrapper.find("#project-menu").exists()).toBe(false);

    await openMenu(wrapper);
    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    await nextTick();
    expect(wrapper.find("#project-menu").exists()).toBe(false);
  });

  it("labels unavailable projects and keeps them disabled", async () => {
    const state = baseState();
    state.recent = [currentRecent, { ...otherRecent, available: false }];
    const { wrapper } = mountAppBar(state);
    await openMenu(wrapper);
    const row = wrapper.get(".project-menu-row");
    expect(row.attributes("disabled")).toBeDefined();
    expect(row.text()).toContain("不可用");
  });

  it("shows an explicit empty state when there are no other recent projects", async () => {
    const state = baseState();
    state.recent = [currentRecent];
    const { wrapper } = mountAppBar(state);
    await openMenu(wrapper);
    expect(wrapper.find(".project-menu-row").exists()).toBe(false);
    expect(wrapper.text()).toContain("还没有其它最近项目");
    expect(wrapper.text()).toContain("打开其它项目");
  });

  it("deduplicates recent paths written with different separators", async () => {
    const state = baseState();
    state.recent = [
      { ...currentRecent, root: "C:/research/ddpm-2d" },
      { ...otherRecent, root: "C:/research/ddpm-secondary/" },
      otherRecent,
    ];
    const { wrapper } = mountAppBar(state);
    await openMenu(wrapper);
    const rows = wrapper.findAll(".project-menu-row");
    expect(rows).toHaveLength(1);
    expect(rows[0].text()).toContain(otherRecent.name);
  });

  it("removes the duplicate topbar reading-mode switch", () => {
    const { wrapper } = mountAppBar();
    expect(wrapper.find(".work-mode-switch").exists()).toBe(false);
  });

  it("exposes the real navigation visibility on the 导航 toggle", async () => {
    const { wrapper, navigation } = mountAppBar();
    const hidden = wrapper.get('button[aria-label="显示或隐藏项目导航"]');
    expect(hidden.attributes("aria-pressed")).toBe("false");
    expect(hidden.attributes("aria-expanded")).toBe("false");

    navigation.setNavigationVisible(true);
    await nextTick();
    const shown = wrapper.get('button[aria-label="显示或隐藏项目导航"]');
    expect(shown.attributes("aria-pressed")).toBe("true");
    expect(shown.attributes("aria-expanded")).toBe("true");
  });

  it("shows the empty shell without a project and opens the project dialog", async () => {
    const state = baseState();
    state.project = null;
    state.recent = [];
    const { wrapper, workspace } = mountAppBar(state);
    expect(wrapper.find(".project-switcher").exists()).toBe(false);
    expect(wrapper.text()).toContain("未打开项目");
    await wrapper.get(".primary-button").trigger("click");
    expect(workspace.openDialog).toHaveBeenCalledTimes(1);
  });
});
