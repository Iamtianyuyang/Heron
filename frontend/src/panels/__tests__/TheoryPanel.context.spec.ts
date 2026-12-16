import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { nextTick, reactive } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import TheoryPanel from "../TheoryPanel.vue";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { NavigationKey } from "../../composables/useNavigation";
import { BridgeKey } from "../../lib/bridge";
import { classifyLink, type DocLink } from "../../lib/markdown";
import { saveTheoryRegistry } from "../../lib/theoryRegistrySave";
import type { TheoryLink, TheoryRegion } from "../../lib/types";

vi.mock("../../lib/monaco", () => ({ MONACO_THEME: "heron-workbench", monaco: { editor: { getEditors: () => [] } } }));
vi.stubGlobal("CSS", {});
// jsdom has no layout, and the find flow reveals its match by scrolling it into view.
Element.prototype.scrollIntoView ??= () => {};

afterEach(() => {
  for (const panel of mountedPanels.splice(0)) {
    panel.unmount();
  }
  localStorage.clear();
  document.body.innerHTML = "";
});

const mountedPanels: VueWrapper[] = [];

const quote = { text: "Theory", prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };

function region(): TheoryRegion {
  return {
    id: "reg_a", parentId: null, muted: false, color: 0,
    theory: { path: "theory/a.md", heading: [], start: quote, end: quote },
    kind: "definition", label: "Theory", summary: "", source: "user",
    review: "confirmed", createdAt: "", updatedAt: "",
  };
}

function link(muted = false): TheoryLink {
  return {
    id: "lnk_a", regionId: "reg_a", muted, role: "implements", note: "",
    source: "user", review: "confirmed", createdAt: "", updatedAt: "",
    theory: { path: "theory/a.md", heading: [], quote },
    code: { path: "code/a.py", start: 1, end: 1, snippet: "target", hash: "sha256:1", language: null, symbol: null },
  };
}

function makeView(options: { region?: boolean; muted?: boolean; warnings?: string[] } = {}) {
  return {
    path: "theory/links.yaml",
    file: {
      schema: 1,
      regions: options.region ? [region()] : [],
      links: options.muted !== undefined ? [link(options.muted)] : [],
      evidence: [],
    },
    hash: "hash-a",
    exists: true,
    warnings: options.warnings ?? [],
  };
}

interface MountOptions {
  pdf?: boolean;
  pdfArea?: boolean;
  view?: ReturnType<typeof makeView>;
  codeSelection?: { path: string; startLine: number; endLine: number; text: string } | null;
  agent?: boolean;
  markdown?: string;
}

function mountPanel(options: MountOptions = {}) {
  const view = options.view ?? makeView();
  const state = reactive({
    project: { root: "project-a", codeRoots: ["code"] },
    theoryPath: options.pdf ? "theory/a.pdf" : "theory/a.md",
    theoryFile: options.pdf
      ? null
      : { path: "theory/a.md", content: options.markdown ?? "# Theory\n\nThe target passage is selected." },
    theoryBinary: options.pdf ? { path: "theory/a.pdf", base64: "" } : null,
    theoryLoading: false,
    theoryError: null,
    theoryPaths: [options.pdf ? "theory/a.pdf" : "theory/a.md"],
    tree: null,
    file: options.codeSelection
      ? { path: options.codeSelection.path, content: "target" }
      : null,
    selectedPath: options.codeSelection?.path ?? null,
    activeLine: options.codeSelection?.startLine ?? 1,
    codeSelection: options.codeSelection ?? null,
  });
  const navigation = { openCode: vi.fn(), codeJump: { value: null } };
  const agent = {
    state: reactive({ running: false, prompt: "", settings: { agentProgram: "codex" }, messages: [] as { role: string; text: string }[] }),
    configured: { value: true },
    openSettings: vi.fn(),
    send: vi.fn().mockResolvedValue(undefined),
  };
  const bridge = {
    loadTheoryLinks: vi.fn().mockResolvedValue(view),
    readProjectFile: vi.fn().mockResolvedValue({ content: "target" }),
    saveTheoryLinks: vi.fn().mockResolvedValue(view),
    copyText: vi.fn().mockResolvedValue(undefined),
    openExternalUrl: vi.fn().mockResolvedValue(undefined),
  };
  const wrapper = mount(TheoryPanel, {
    attachTo: document.body,
    global: {
      provide: {
        [WorkspaceKey]: { state, setActiveLine: vi.fn() },
        [NavigationKey]: navigation,
        [BridgeKey]: bridge,
        ...(options.agent ? { [AgentSessionKey]: agent } : {}),
      },
      stubs: {
        teleport: true,
        AgentSessionKey: { template: "<div />" },
        DocReader: {
          props: ["html"],
          template: '<article class="doc-markdown" v-html="html" />',
          methods: { quoteResolves: () => true, scrollToQuote: () => true, setSelectedRegion: () => {} },
        },
        PdfReader: {
          template: options.pdfArea
            ? '<div class="pdf-pages"><div class="pdf-reader" data-digest="digest"><div class="pdf-page" data-page="0"></div></div>PDF target passage</div>'
            : '<div class="pdf-pages">PDF target passage</div>',
          data: () => options.pdfArea ? { textReady: false, documentDigest: "digest" } : {},
          methods: { quoteResolves: () => true, setSelectedRegion: () => {}, scrollToQuote: () => true },
        },
        AlignmentOverview: {
          template: "<div />",
        },
        RegionPicker: {
          props: ["regions"],
          template: '<div class="region-picker-stub" />',
        },
        EvidencePreview: { template: "<div />" },
      },
    },
  });
  mountedPanels.push(wrapper);
  return { wrapper, state, bridge, navigation, agent, view };
}

function setupOf(wrapper: VueWrapper) {
  return (wrapper.vm.$ as unknown as { setupState: {
    regionFormOpen: boolean;
    regionForm: { label: string; summary: string };
    regionDraft: { quote: { text: string } } | null;
    regionEditingId: string | null;
    regionPickOpen: boolean;
    pendingDelete: string | null;
    undoStack: unknown[];
    redoStack: unknown[];
    handleNavigate: (link: DocLink) => void;
    openLinkReview: () => void;
    onRegionPicked: (id: string) => void;
    linkNotice: string | null;
    linkNoticeTone: string;
    setLinkNotice: (text: string, tone?: string) => void;
    linksError: string | null;
    registryLoadError: string | null;
    registrySaveError: string | null;
    registryWarnings: string[];
    footerDisclosure: "regions" | "links" | null;
    theorySelection: { quote: { text: string; prefix: string; suffix: string; ordinal: number; hash: string }; start: { text: string; prefix: string; suffix: string; ordinal: number; hash: string }; end: { text: string; prefix: string; suffix: string; ordinal: number; hash: string } } | null;
    openRegionForm: () => void;
    undoLastChange: () => Promise<void>;
    redoLastChange: () => Promise<void>;
    askAgentForPartition: () => Promise<void>;
    partitionScope: string | null;
  } }).setupState;
}

function selectText(wrapper: VueWrapper, selector: string, text: string) {
  const container = wrapper.get(selector).element;
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  let node: Node | null = null;
  while (walker.nextNode()) {
    if (walker.currentNode.textContent?.includes(text)) {
      node = walker.currentNode;
      break;
    }
  }
  if (!node) {
    throw new Error(`text not found: ${text}`);
  }
  const start = node.textContent?.indexOf(text) ?? -1;
  const range = document.createRange();
  range.setStart(node, start);
  range.setEnd(node, start + text.length);
  Object.defineProperty(range, "getBoundingClientRect", {
    value: () => new DOMRect(40, 50, 120, 20),
  });
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  return container as HTMLElement;
}

async function settle() {
  await nextTick();
  await nextTick();
  await flushPromises();
}

function menuItems(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
}

function itemByLabel(label: string): HTMLElement {
  const item = menuItems().find(
    (candidate) => candidate.querySelector(".context-menu-label")?.textContent === label,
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

function submenuLabels(): string[] {
  return [...document.querySelectorAll<HTMLElement>("[data-context-subaction]")].map(
    (item) => item.querySelector(".context-menu-label")?.textContent ?? "",
  );
}

async function openContextMenu(element: HTMLElement) {
  element.dispatchEvent(new MouseEvent("contextmenu", {
    bubbles: true,
    cancelable: true,
    clientX: 40,
    clientY: 50,
  }));
  await settle();
}

it("opens an external document link through the desktop bridge", async () => {
  const { wrapper, bridge } = mountPanel();
  await settle();
  const href = "https://example.com/paper#results";

  setupOf(wrapper).handleNavigate(classifyLink(href, "theory/a.md", new Set()));

  expect(bridge.openExternalUrl).toHaveBeenCalledExactlyOnceWith(href);
});

it.each([
  ["//example.com/paper", "https://example.com/paper"],
  ["mailto:author@example.com", "mailto:author@example.com"],
])("opens %s through the desktop bridge as %s", async (href, target) => {
  const { wrapper, bridge } = mountPanel();
  await settle();

  setupOf(wrapper).handleNavigate(classifyLink(href, "theory/a.md", new Set()));

  expect(bridge.openExternalUrl).toHaveBeenCalledExactlyOnceWith(target);
});

it.each(["missing.md", "javascript:void(0)"])(
  "does not send %s to the desktop opener",
  async (href) => {
    const { wrapper, bridge } = mountPanel();
    await settle();

    setupOf(wrapper).handleNavigate(classifyLink(href, "theory/a.md", new Set()));

    expect(bridge.openExternalUrl).not.toHaveBeenCalled();
  },
);

it("opens the selection menu without clearing the selection and disables linking without code", async () => {
  const { wrapper, bridge } = mountPanel();
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "target passage");
  await openContextMenu(target);

  expect(labels()).toEqual(["复制选区", "创建理论区域", "关联代码", "查找对应实现", "添加笔记"]);
  expect(window.getSelection()?.toString()).toBe("target passage");
  const linkCode = itemByLabel("关联代码");
  expect(linkCode.getAttribute("aria-disabled")).toBe("true");
  expect(
    document.getElementById(linkCode.getAttribute("aria-describedby") ?? "")?.textContent,
  ).toContain("先在源码中选择一段代码");

  itemByLabel("复制选区").click();
  await settle();
  expect(bridge.copyText).toHaveBeenCalledWith("target passage");
  expect(document.querySelector('[role="menu"]')).toBeNull();
});

it("creates a region from the selection menu with the existing inline card", async () => {
  const { wrapper } = mountPanel();
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "target passage");
  await openContextMenu(target);
  itemByLabel("创建理论区域").click();
  await settle();

  const setup = setupOf(wrapper);
  expect(setup.regionFormOpen).toBe(true);
  expect(setup.regionForm.label).toBe("target passage");
  expect(setup.regionDraft?.quote.text).toBe("target passage");
});

it("opens the existing region picker when linking a selection with a code selection", async () => {
  const { wrapper } = mountPanel({
    view: makeView({ region: true }),
    codeSelection: { path: "code/a.py", startLine: 1, endLine: 1, text: "target" },
  });
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "target passage");
  await openContextMenu(target);
  itemByLabel("关联代码").click();
  await settle();

  expect(setupOf(wrapper).regionPickOpen).toBe(true);
});

it("follows a source link back into a PDF when there is no Markdown file", async () => {
  const view = makeView({ region: true });
  const target = view.file.regions[0];
  target.theory.path = "theory/a.pdf";
  const { wrapper, state } = mountPanel({ pdf: true, view });
  await flushPromises();
  expect(state.theoryFile).toBeNull();
  window.dispatchEvent(new CustomEvent("heron-focus-region", {
    detail: { path: target.theory.path, regionId: target.id },
  }));
  await flushPromises();
  expect(wrapper.get(".doc-footer-context").text()).toBe(target.label);
});

it("focuses an area-anchored PDF region before every text layer is ready", async () => {
  const view = makeView({ region: true });
  const target = view.file.regions[0];
  target.theory.path = "theory/a.pdf";
  target.theory.area = { page: 1, left: 0, top: 500_000, right: 500_000, bottom: 700_000, digest: "digest" };
  const { wrapper, state } = mountPanel({ pdf: true, pdfArea: true, view });
  await flushPromises();
  const reader = wrapper.get(".pdf-reader").element as HTMLElement;
  const sheet = wrapper.get('.pdf-page[data-page="0"]').element as HTMLElement;
  reader.getBoundingClientRect = () => new DOMRect(0, 0, 600, 800);
  sheet.getBoundingClientRect = () => new DOMRect(0, 100, 600, 800);
  expect(state.theoryFile).toBeNull();
  window.dispatchEvent(new CustomEvent("heron-focus-region", {
    detail: { path: target.theory.path, regionId: target.id },
  }));
  await flushPromises();
  expect(reader.scrollTop).toBeGreaterThan(0);
  expect(wrapper.get(".doc-footer-context").text()).toBe(target.label);
});

it("opens the selection menu from a PDF text-layer selection", async () => {
  const { wrapper } = mountPanel({ pdf: true });
  await settle();
  const target = selectText(wrapper, ".pdf-pages", "PDF target passage");
  await openContextMenu(target);
  expect(labels()).toEqual(["复制选区", "创建理论区域", "关联代码", "查找对应实现", "添加笔记"]);
});

it("opens the selection menu with Shift+F10 and restores focus on Escape", async () => {
  const { wrapper } = mountPanel();
  await settle();
  const scroll = wrapper.get(".theory-scroll").element as HTMLElement;
  scroll.focus();
  selectText(wrapper, ".doc-markdown", "target passage");
  scroll.dispatchEvent(new KeyboardEvent("keydown", {
    key: "F10",
    shiftKey: true,
    bubbles: true,
    cancelable: true,
  }));
  await settle();
  expect(document.querySelector('[role="menu"]')).not.toBeNull();
  const menu = document.querySelector<HTMLElement>('[role="menu"]')!;
  menu.dispatchEvent(new KeyboardEvent("keydown", {
    key: "Escape",
    bubbles: true,
    cancelable: true,
  }));
  await settle();
  expect(document.querySelector('[role="menu"]')).toBeNull();
  expect(document.activeElement).toBe(scroll);
});

it("copies LaTeX only for a complete formula selection", async () => {
  const { wrapper, bridge } = mountPanel({ markdown: "Before $x^2 + y^2$ after" });
  await settle();
  const math = wrapper.get(".math-inline").element;
  const range = document.createRange();
  range.selectNodeContents(math);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  Object.defineProperty(range, "getBoundingClientRect", { value: () => new DOMRect(40, 50, 120, 20) });
  await openContextMenu(math as HTMLElement);
  itemByLabel("复制 LaTeX").click();
  await settle();
  expect(bridge.copyText).toHaveBeenCalledWith("x^2 + y^2");
});

it("does not save when the code selection changes while choosing a theory region", async () => {
  const { wrapper, state, bridge } = mountPanel({
    view: makeView({ region: true }),
    codeSelection: { path: "code/a.py", startLine: 1, endLine: 1, text: "target" },
  });
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "target passage");
  await openContextMenu(target);
  itemByLabel("关联代码").click();
  await settle();
  expect(setupOf(wrapper).regionPickOpen).toBe(true);

  state.codeSelection = { path: "code/b.py", startLine: 2, endLine: 2, text: "other" };
  setupOf(wrapper).onRegionPicked("reg_a");
  await settle();

  expect(bridge.saveTheoryLinks).not.toHaveBeenCalled();
  expect(setupOf(wrapper).linkNotice).toContain("代码选区已改变");
  expect(setupOf(wrapper).linkNotice).toContain("未保存关联");
});

it("lets only one matching ready panel save a registry request", async () => {
  const first = mountPanel();
  const second = mountPanel();
  await settle();
  const result = await saveTheoryRegistry(makeView().file, "project-a", makeView());
  expect(result).toBe(true);
  expect(first.bridge.saveTheoryLinks).toHaveBeenCalledOnce();
  expect(second.bridge.saveTheoryLinks).not.toHaveBeenCalled();

  const mismatch = await saveTheoryRegistry(makeView().file, "project-b", makeView());
  expect(mismatch).toBe(false);
  expect(first.bridge.saveTheoryLinks).toHaveBeenCalledOnce();
  expect(second.bridge.saveTheoryLinks).not.toHaveBeenCalled();
});

it("undoes a save from a refreshed code snapshot without removing the external region", async () => {
  const { bridge, wrapper, view } = mountPanel();
  await settle();
  setupOf(wrapper).undoStack = [view.file];
  const external = { ...makeView({ region: true }), hash: "hash-external" };
  const saved = { ...makeView({ region: true, muted: false }), hash: "hash-saved" };
  bridge.saveTheoryLinks.mockResolvedValueOnce(saved);
  expect(await saveTheoryRegistry(saved.file, "project-a", external)).toBe(true);
  expect(bridge.saveTheoryLinks).toHaveBeenCalledWith(saved.file, external.hash, "project-a");

  bridge.saveTheoryLinks.mockResolvedValueOnce(external);
  await setupOf(wrapper).undoLastChange();
  expect(bridge.saveTheoryLinks).toHaveBeenLastCalledWith(external.file, saved.hash, "project-a");
  expect(setupOf(wrapper).undoStack).toHaveLength(0);
});

it("reports a base-hash conflict and refreshes the registry", async () => {
  const { wrapper, bridge } = mountPanel();
  await settle();
  bridge.saveTheoryLinks.mockRejectedValueOnce(new Error("theory/links.yaml changed outside Heron; reload before saving"));
  const changed = vi.fn();
  window.addEventListener("heron-links-changed", changed);
  const result = await saveTheoryRegistry(makeView().file, "project-a", { ...makeView(), hash: "hash-stale" });
  await settle();
  window.removeEventListener("heron-links-changed", changed);
  expect(result).toBe(false);
  expect(bridge.loadTheoryLinks).toHaveBeenCalledTimes(2);
  expect(setupOf(wrapper).linksError).toBe("关联数据已更新，请重试。");
  expect(wrapper.get(".doc-registry-status").text()).toContain("关联数据已更新，请重试。");
  expect(wrapper.get(".doc-registry-status").text()).not.toContain("保存失败");
  expect(changed).toHaveBeenCalledOnce();
});

it("preserves the read error when a conflict refresh fails", async () => {
  const { wrapper, bridge } = mountPanel();
  await settle();
  bridge.saveTheoryLinks.mockRejectedValueOnce(new Error("theory/links.yaml changed outside Heron; reload before saving"));
  bridge.loadTheoryLinks.mockRejectedValueOnce(new Error("registry read failed"));
  const changed = vi.fn();
  window.addEventListener("heron-links-changed", changed);
  expect(await saveTheoryRegistry(makeView().file, "project-a", { ...makeView(), hash: "hash-stale" })).toBe(false);
  window.removeEventListener("heron-links-changed", changed);
  expect(bridge.loadTheoryLinks).toHaveBeenCalledTimes(2);
  expect(setupOf(wrapper).registryLoadError).toBe("registry read failed");
  expect(wrapper.get(".doc-registry-status").text()).toContain("关联文件读取失败");
  expect(changed).not.toHaveBeenCalled();
});

it("opens the linked code from 定位关联代码", async () => {
  const { wrapper, navigation } = mountPanel({ view: makeView({ region: true, muted: false }) });
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "Theory");
  await openContextMenu(target);
  itemByLabel("定位关联代码").click();
  await settle();
  expect(navigation.openCode).toHaveBeenCalledWith("code/a.py", 1);
});

it("shows grouped association actions and sends exact selection context to a configured Agent", async () => {
  const { wrapper, agent } = mountPanel({ view: makeView({ region: true, muted: false }), agent: true });
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "Theory");
  await openContextMenu(target);
  expect(labels()).toEqual([
    "复制选区",
    "创建理论区域",
    "关联代码",
    "查找对应实现",
    "编辑区域",
    "拆分区域",
    "定位关联代码",
    "编辑关联",
    "解除关联",
    "AI 解读",
    "发送至 Agent",
    "添加笔记",
  ]);
  itemByLabel("AI 解读").click();
  await settle();
  expect(submenuLabels()).toEqual([
    "解释理论",
    "推导公式",
    "解释符号与变量",
    "生成伪代码",
    "对照代码实现",
  ]);
  itemByLabel("解释理论").click();
  await settle();
  expect(agent.send).toHaveBeenCalledOnce();
  expect(agent.state.prompt).toContain("Theory");
  expect(agent.state.prompt).toContain("code/a.py");
});

it("opens Agent settings instead of sending when the Agent is unconfigured", async () => {
  const { wrapper, agent } = mountPanel({ agent: true });
  agent.configured.value = false;
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "target passage");
  await openContextMenu(target);
  itemByLabel("AI 解读").click();
  await settle();
  itemByLabel("解释理论").click();
  await settle();
  expect(agent.openSettings).toHaveBeenCalledOnce();
  expect(agent.send).not.toHaveBeenCalled();
});

it("opens a review-row menu and requires confirmation before deleting", async () => {
  const { wrapper, bridge } = mountPanel({ view: makeView({ region: true, muted: true }) });
  await settle();
  setupOf(wrapper).openLinkReview();
  await settle();
  const row = wrapper.get('[data-review-link-id="lnk_a"]');
  await openContextMenu(row.element as HTMLElement);
  expect(labels()).toEqual(["打开代码", "打开复核", "恢复提醒", "删除"]);

  itemByLabel("删除").click();
  await settle();
  expect(bridge.saveTheoryLinks).not.toHaveBeenCalled();
  expect(setupOf(wrapper).pendingDelete).toBe("lnk_a");
  const currentRow = wrapper.get('[data-review-link-id="lnk_a"]');
  expect(currentRow.text()).toContain("确认删除");

  await currentRow.get("button.is-danger").trigger("click");
  await settle();
  expect(bridge.saveTheoryLinks).toHaveBeenCalledTimes(1);
  expect((bridge.saveTheoryLinks.mock.calls[0][0] as { links: TheoryLink[] }).links).toHaveLength(0);
});

it("routes review-row menu actions through the existing code, review, and mute flows", async () => {
  const { wrapper, bridge, navigation } = mountPanel({
    view: makeView({ region: true, muted: true }),
  });
  await settle();
  setupOf(wrapper).openLinkReview();
  await settle();

  await openContextMenu(wrapper.get('[data-review-link-id="lnk_a"]').element as HTMLElement);
  itemByLabel("打开代码").click();
  await settle();
  expect(navigation.openCode).toHaveBeenCalledWith("code/a.py", 1);

  await openContextMenu(wrapper.get('[data-review-link-id="lnk_a"]').element as HTMLElement);
  itemByLabel("打开复核").click();
  await settle();
  expect(document.activeElement).toBe(wrapper.get(".doc-review-drawer").element);

  await openContextMenu(wrapper.get('[data-review-link-id="lnk_a"]').element as HTMLElement);
  itemByLabel("恢复提醒").click();
  await settle();
  expect(bridge.saveTheoryLinks).toHaveBeenCalledTimes(1);
  expect((bridge.saveTheoryLinks.mock.calls[0][0] as { links: TheoryLink[] }).links[0].muted).toBe(false);
});

it("keeps primary toolbar actions visible and moves secondary actions into More", async () => {
  const f = mountPanel({ view: makeView({ region: true }), agent: true });
  await settle();
  const setup = setupOf(f.wrapper);
  setup.undoStack = [{}];
  setup.redoStack = [{}];
  await settle();

  const toolbarLabels = f.wrapper
    .findAll(".doc-path-row button")
    .map((button) => button.text().trim());
    expect(toolbarLabels).toEqual(["编辑文档", "关联", "更多"]);

  const more = f.wrapper.findAll(".doc-path-row button")
    .find((button) => button.text().trim() === "更多")!;
  await more.trigger("click");
  await settle();
  expect(labels()).toEqual([
    "目录",
    "查找",
    "AI 分区",
    "建区域",
    "关联代码",
    "撤销",
    "重做",
    "总览",
    "原理区域 1",
    "关联代码 0",
    "复核关联",
    "隐藏原文批注",
  ]);

  const directory = itemByLabel("目录");
  expect(directory.getAttribute("aria-disabled")).toBe("true");
  expect(
    document.getElementById(directory.getAttribute("aria-describedby") ?? "")?.textContent,
  ).toContain("文档没有目录");
  const createRegion = itemByLabel("建区域");
  expect(createRegion.getAttribute("aria-disabled")).toBe("true");
  expect(createRegion.getAttribute("title")).toBe("先在正文中选择一段文字");
  expect(itemByLabel("查找").getAttribute("title")).toBe(
    "在文档中查找（Ctrl/Cmd+F）",
  );
  expect(itemByLabel("撤销").getAttribute("title")).toBe(
    "撤销上一步关联或区域改动（Ctrl/Cmd+Z）",
  );
  expect(itemByLabel("重做").getAttribute("title")).toBe(
    "重做上一步撤销（Ctrl/Cmd+Shift+Z）",
  );
  itemByLabel("隐藏原文批注").click();
  await settle();
  await more.trigger("click");
  await settle();
  expect(labels()).toContain("显示原文批注");
});

it("opens More from the keyboard and restores focus on Escape or selection", async () => {
  const f = mountPanel();
  await settle();
  const more = f.wrapper.findAll(".doc-path-row button")
    .find((button) => button.text().trim() === "更多")!;
  (more.element as HTMLElement).focus();
  await more.trigger("keydown", { key: "ArrowDown" });
  await settle();
  expect(document.querySelector('[role="menu"]')).not.toBeNull();
  const menu = document.querySelector<HTMLElement>('[role="menu"]')!;
  menu.dispatchEvent(new KeyboardEvent("keydown", {
    key: "Escape",
    bubbles: true,
    cancelable: true,
  }));
  await settle();
  expect(document.querySelector('[role="menu"]')).toBeNull();
  expect(document.activeElement).toBe(more.element);

  await more.trigger("click");
  await settle();
  itemByLabel("查找").click();
  await settle();
  expect(document.querySelector('[role="menu"]')).toBeNull();
  expect(f.wrapper.find("#doc-find").exists()).toBe(true);
  expect(document.activeElement).toBe(f.wrapper.get(".doc-find-input").element);
});

it("keeps the find position while a Chinese IME commits Enter", async () => {
  const f = mountPanel({ markdown: "# Theory\n\nalpha beta alpha gamma alpha" });
  await settle();
  const more = f.wrapper.findAll(".doc-path-row button")
    .find((button) => button.text().trim() === "更多")!;
  await more.trigger("click");
  await settle();
  itemByLabel("查找").click();
  await settle();
  const input = f.wrapper.get(".doc-find-input");
  await input.setValue("alpha");
  const count = () => f.wrapper.get(".doc-find-count").text();
  await vi.waitFor(() => expect(count()).toBe("1 / 3"));

  await input.trigger("keydown", { key: "Enter", isComposing: true });
  const composing = new KeyboardEvent("keydown", {
    key: "Enter",
    bubbles: true,
    cancelable: true,
  });
  Object.defineProperty(composing, "keyCode", { value: 229 });
  input.element.dispatchEvent(composing);
  await settle();
  expect(count()).toBe("1 / 3");

  await input.trigger("keydown", { key: "Enter" });
  await settle();
  expect(count()).toBe("2 / 3");
});

it("asks before widening a short selection to the whole document", async () => {
  const { wrapper, agent } = mountPanel({ agent: true });
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "target passage");
  await openContextMenu(target);

  await setupOf(wrapper).askAgentForPartition();
  await settle();

  expect(agent.send).not.toHaveBeenCalled();
  expect(wrapper.text()).toContain("当前选区只有 14 字");
  expect(wrapper.text()).toContain("明确对整篇文档分区");
});

it("offers explicit whole-document and selection scopes from the AI partition submenu", async () => {
  const { wrapper, agent } = mountPanel({ agent: true });
  await settle();
  const more = wrapper.findAll(".doc-path-row button")
    .find((button) => button.text().trim() === "更多")!;
  await more.trigger("click");
  await settle();
  itemByLabel("AI 分区").click();
  await settle();

  expect(submenuLabels()).toEqual(["整篇文档", "仅当前选段"]);
  const selection = itemByLabel("仅当前选段");
  expect(selection.getAttribute("aria-disabled")).toBe("true");
  expect(
    document.getElementById(selection.getAttribute("aria-describedby") ?? "")?.textContent,
  ).toContain("先在正文中选择一段文字");

  const reply = JSON.stringify({
    regions: [
      {
        quote: "The target passage",
        end_quote: "is selected.",
        kind: "definition",
        label: "目标段",
        summary: "",
      },
    ],
  });
  agent.send.mockImplementationOnce(async (options: { partition: (text: string) => number }) => {
    options.partition(`\`\`\`json\n${reply}\n\`\`\``);
  });
  itemByLabel("整篇文档").click();
  await settle();

  expect(agent.send).toHaveBeenCalledTimes(1);
  expect(agent.state.prompt).toContain("只使用三引号内的文字");
  expect(agent.state.prompt).not.toContain("本次只分区选段");
  expect(setupOf(wrapper).partitionScope).toBe("整篇文档");
});

it("adds a note through the existing region summary form", async () => {
  const { wrapper } = mountPanel({ view: makeView({ region: true }) });
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "Theory");
  await openContextMenu(target);
  itemByLabel("添加笔记").click();
  await settle();

  const setup = setupOf(wrapper);
  expect(setup.regionFormOpen).toBe(true);
  expect(setup.regionEditingId).toBe("reg_a");
  expect(setup.regionForm.label).toBe("Theory");
});

it("requires confirmation before removing the selected region link", async () => {
  const { wrapper, bridge } = mountPanel({ view: makeView({ region: true, muted: false }) });
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "Theory");
  await openContextMenu(target);
  itemByLabel("解除关联").click();
  await settle();
  expect(setupOf(wrapper).pendingDelete).toBe("lnk_a");
  expect(bridge.saveTheoryLinks).not.toHaveBeenCalled();

  selectText(wrapper, ".doc-markdown", "Theory");
  await openContextMenu(target);
  itemByLabel("确认解除关联").click();
  await settle();
  expect(bridge.saveTheoryLinks).toHaveBeenCalledTimes(1);
  expect((bridge.saveTheoryLinks.mock.calls[0][0] as { links: TheoryLink[] }).links).toHaveLength(0);
});

it("routes 查找对应实现 through the local candidate search for the region", async () => {
  const { wrapper } = mountPanel({ view: makeView({ region: true }) });
  await settle();
  const target = selectText(wrapper, ".doc-markdown", "Theory");
  await openContextMenu(target);
  itemByLabel("查找对应实现").click();
  await settle();

  expect(setupOf(wrapper).linkNotice).toContain("算法索引尚未就绪");
});

it("shows the scope of accepted partition drafts in the existing draft strip", async () => {
  const { wrapper, agent } = mountPanel({ agent: true });
  await settle();
  const reply = JSON.stringify({
    regions: [
      {
        quote: "The target passage",
        end_quote: "is selected.",
        kind: "definition",
        label: "目标段",
        summary: "",
      },
    ],
  });
  agent.send.mockImplementationOnce(async (options: { partition: (text: string) => number }) => {
    options.partition(`\`\`\`json\n${reply}\n\`\`\``);
  });

  await setupOf(wrapper).askAgentForPartition();
  await settle();

  expect(agent.send).toHaveBeenCalledTimes(1);
  expect(setupOf(wrapper).partitionScope).toBe("整篇文档");
  expect(wrapper.get(".doc-partitions").text()).toContain("整篇文档");
  expect(wrapper.get(".doc-partitions").text()).toContain("目标段");
});

it("keeps many regions and links in one compact footer disclosure", async () => {
  const regions = Array.from({ length: 8 }, (_, index) => ({
    ...region(),
    id: `reg_${index}`,
    label: `Long region label ${index} that must stay readable in the disclosure`,
  }));
  const links = Array.from({ length: 14 }, (_, index) => ({
    ...link(),
    id: `lnk_${index}`,
    regionId: regions[index % regions.length].id,
    code: { ...link().code, start: index + 1, end: index + 2, hash: `sha256:${index}` },
  }));
  const view = { ...makeView(), file: { ...makeView().file, regions, links } };
  const { wrapper } = mountPanel({ view });
  await flushPromises();

  const footer = wrapper.get(".doc-footer");
  expect(footer.text()).toContain("原理区域");
  expect(footer.text()).toContain("8");
  expect(footer.text()).toContain("关联代码");
  expect(footer.text()).toContain("14");
  expect(wrapper.find(".doc-region").exists()).toBe(false);
  expect(wrapper.find(".doc-association").exists()).toBe(false);

  await wrapper.get('[aria-label="原理区域 8 个，打开列表与操作"]').trigger("click");
  await nextTick();
  const panel = wrapper.get("#doc-regions-panel");
  expect(panel.attributes("role")).toBe("dialog");
  expect(panel.attributes("aria-modal")).toBe("false");
  expect(panel.findAll(".doc-region")).toHaveLength(8);
  expect(panel.text()).toContain("Long region label 7 that must stay readable in the disclosure");
  expect(document.activeElement).toBe(panel.element);

  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  await nextTick();
  expect(wrapper.find("#doc-regions-panel").exists()).toBe(false);
  expect(document.activeElement).toBe(
    wrapper.get('[aria-label="原理区域 8 个，打开列表与操作"]').element,
  );
});

it("closes the region disclosure and returns focus after selecting a region", async () => {
  const { wrapper } = mountPanel({ view: makeView({ region: true }) });
  await settle();

  const trigger = wrapper.get('[aria-label="原理区域 1 个，打开列表与操作"]');
  await trigger.trigger("click");
  await nextTick();
  expect(wrapper.find("#doc-regions-panel").exists()).toBe(true);

  await wrapper.get("#doc-regions-panel .doc-region").trigger("click");
  await nextTick();
  await nextTick();

  expect(wrapper.find("#doc-regions-panel").exists()).toBe(false);
  expect(document.activeElement).toBe(trigger.element);
});

it("tones success and failure notices differently and announces the tone", async () => {
  const { wrapper } = mountPanel();
  await settle();
  const setup = setupOf(wrapper);

  setup.setLinkNotice("已建立区域「前向过程」", "success");
  await nextTick();
  const success = wrapper.get(".doc-link-notice");
  expect(success.classes()).toContain("is-success");
  expect(success.attributes("aria-live")).toBe("polite");
  expect(success.text()).toContain("成功");

  setup.setLinkNotice("关联代码不存在：code/a.py", "danger");
  await nextTick();
  const failure = wrapper.get(".doc-link-notice");
  expect(failure.classes()).toContain("is-danger");
  expect(failure.text()).toContain("错误");
});

it("suggests a readable formula label without slicing at 24 characters", async () => {
  const { wrapper } = mountPanel();
  await settle();
  const setup = setupOf(wrapper);
  const formula = "q(xt∣x0)=N(αˉt x0,(1−αˉt)I)";
  const quote = { text: formula, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
  setup.theorySelection = {
    quote,
    start: { ...quote },
    end: { ...quote },
  };
  setup.openRegionForm();
  await nextTick();

  expect(setup.regionForm.label).toBe(formula);
  expect(setup.regionForm.label.endsWith("(")).toBe(false);
});

it("keeps a generic save failure visible after the disclosure closes", async () => {
  const { wrapper, bridge } = mountPanel({ view: makeView({ region: true }) });
  await settle();
  bridge.saveTheoryLinks.mockRejectedValueOnce(new Error("cannot write theory/links.yaml: permission denied"));
  await wrapper.get('[aria-label="原理区域 1 个，打开列表与操作"]').trigger("click");
  await wrapper.get("#doc-regions-panel .doc-region-tone").trigger("click");
  await wrapper.get('[aria-label="颜色 8"]').trigger("click");
  await settle();

  const status = wrapper.get(".doc-registry-status");
  expect(status.text()).toContain("关联文件保存失败");
  expect(status.text()).not.toContain("读取失败");
  await wrapper.get(".doc-footer-return").trigger("click");
  await nextTick();
  expect(wrapper.get(".doc-registry-status").text()).toContain("关联文件保存失败");
  await wrapper.get(".doc-registry-status button").trigger("click");
  expect(wrapper.get("#doc-registry-panel").text()).toContain("permission denied");
  expect(setupOf(wrapper).registrySaveError).toContain("permission denied");
});

it("reports a failed undo and redo through the same durable status", async () => {
  const { wrapper, bridge } = mountPanel({ view: makeView({ region: true }) });
  await settle();
  const setup = setupOf(wrapper);
  setup.undoStack = [makeView({ region: true }).file];
  bridge.saveTheoryLinks.mockRejectedValueOnce(new Error("cannot write theory/links.yaml: disk full"));
  await setup.undoLastChange();
  await settle();
  expect(wrapper.get(".doc-registry-status").text()).toContain("关联文件保存失败");
  setup.redoStack = [makeView({ region: true }).file];
  bridge.saveTheoryLinks.mockRejectedValueOnce(new Error("cannot write theory/links.yaml: disk full"));
  await setup.redoLastChange();
  await settle();
  expect(wrapper.get(".doc-registry-status").text()).toContain("关联文件保存失败");
});

it("keeps partial-load diagnostics separate from blocked saves and readable regions", async () => {
  const warning =
    "theory/links.yaml：区域 `reg_bad` 的字段 label 超过 200 字节（当前 201 字节），已跳过。";
  const { wrapper, bridge } = mountPanel({ view: makeView({ region: true, warnings: [warning] }) });
  await settle();

  const status = wrapper.get(".doc-registry-status");
  expect(status.text()).toContain("已读取 1 条，跳过 1 条。修复后可写。");
  expect(wrapper.find("#doc-registry-panel").exists()).toBe(false);
  const details = status.get("button");
  await details.trigger("click");
  expect(wrapper.get("#doc-registry-panel").text()).toContain(warning);
  expect(wrapper.get(".theory-scroll").isVisible()).toBe(false);
  await wrapper.get(".doc-footer-return").trigger("click");
  expect(wrapper.get(".theory-scroll").isVisible()).toBe(true);
  expect(document.activeElement).toBe(details.element);

  await wrapper.get('[aria-label="原理区域 1 个，打开列表与操作"]').trigger("click");
  expect(wrapper.findAll("#doc-regions-panel .doc-region")).toHaveLength(1);
  await wrapper.get("#doc-regions-panel .doc-region-tone").trigger("click");
  await wrapper.get('[aria-label="颜色 8"]').trigger("click");
  expect(bridge.saveTheoryLinks).not.toHaveBeenCalled();
  expect(wrapper.get('#doc-regions-panel [role="alert"]').text()).toContain("未保存");
  expect(status.text()).toContain("未保存：请先修复无效记录。");
  await status.get("button").trigger("click");
  expect(wrapper.get("#doc-registry-panel").text()).toContain("已读取 1 条，跳过 1 条");
  expect(wrapper.get("#doc-registry-panel").text()).toContain(warning);
  expect(wrapper.text()).not.toContain("关联文件读取失败");
});
