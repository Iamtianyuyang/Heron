import { flushPromises, shallowMount, type VueWrapper } from "@vue/test-utils";
import { reactive, ref } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import TheoryPanel from "../TheoryPanel.vue";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { NavigationKey } from "../../composables/useNavigation";
import { BridgeKey } from "../../lib/bridge";
import type { TheoryLink } from "../../lib/types";

vi.mock("../../lib/monaco", () => ({ MONACO_THEME: "heron-workbench", monaco: { editor: { getEditors: () => [] } } }));

afterEach(() => localStorage.clear());

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

interface PanelView {
  warnings?: string[];
  skippedRecords?: number;
  file: {
    regions: unknown[];
    links: TheoryLink[];
    evidence: unknown[];
  };
  hash: string;
}

interface PanelSetup {
  reader: { documentText?: () => Promise<string> } | null;
  linksView: PanelView | null;
  linksError: string | null;
  registryLoadError: string | null;
  registrySaveError: string | null;
  footerDisclosure: "regions" | "links" | "registry" | null;
  codeResolutions: Record<string, unknown>;
  staleLinkIds: Set<string>;
  partitionDrafts: unknown[] | null;
  partitionBusy: boolean;
  refreshLinks: () => Promise<boolean>;
  persistFile: (view: PanelView, file: PanelView["file"], recordUndo?: boolean) => Promise<boolean>;
  askAgentForPartition: () => Promise<void>;
  openLinkReview: () => void;
  openRegistryLink: (link: TheoryLink) => Promise<void>;
  onOverviewSelectCode: (target: { path: string; line: number }) => Promise<void>;
  copyAlignment: () => Promise<void>;
  exportAlignment: () => Promise<void>;
}

function panelSetup(wrapper: VueWrapper): PanelSetup {
  return (wrapper.vm.$ as unknown as { setupState: PanelSetup }).setupState;
}

function makeView(path = "code/a.py"): PanelView {
  const quote = { text: "Theory", prefix: "", suffix: "", ordinal: 1, hash: "" };
  return {
    file: {
      regions: [],
      links: [{
        id: "lnk_a", regionId: null, muted: false, role: "implements", note: "",
        source: "user", review: "confirmed", createdAt: "", updatedAt: "",
        theory: { path: "theory/a.md", heading: [], quote },
        code: { path, start: 1, end: 1, snippet: "target", hash: "", language: null, symbol: null },
      }],
      evidence: [],
    },
    hash: "x",
  };
}

function fixture() {
  vi.stubGlobal("CSS", {});
  const view = makeView();
  const link = view.file.links[0];
  const state = reactive({ project: { root: "project-a", codeRoots: ["code"] }, theoryPath: "theory/a.md", theoryFile: { path: "theory/a.md", content: "Theory" }, theoryBinary: null, theoryLoading: false, tree: null, file: null, selectedPath: null, activeLine: 1, codeSelection: null, theoryPaths: ["theory/a.md"] });
  const navigation = { openCode: vi.fn(), codeJump: ref(null) };
  const bridge = { loadTheoryLinks: vi.fn().mockResolvedValue(view), readProjectFile: vi.fn().mockResolvedValue({ content: "target" }), copyText: vi.fn(), exportAlignment: vi.fn(), saveTheoryLinks: vi.fn() };
  const agent = {
    state: reactive({ running: false, prompt: "", messages: [] as { role: string; text: string }[] }),
    send: vi.fn().mockResolvedValue(undefined),
  };
  const wrapper = shallowMount(TheoryPanel, { global: {
    provide: {
      [WorkspaceKey]: { state, setActiveLine: vi.fn() },
      [NavigationKey]: navigation,
      [BridgeKey]: bridge,
      [AgentSessionKey]: agent,
    },
    stubs: { DocReader: { template: "<div />", methods: { quoteResolves: () => true, setSelectedRegion: () => {} } } },
  } });
  return { state, bridge, navigation, agent, view, link, wrapper };
}

it("hides the previous summary and warnings after a failed registry reread", async () => {
  const f = fixture();
  document.body.appendChild(f.wrapper.element);
  await flushPromises();
  const setup = panelSetup(f.wrapper);
  setup.linksView = { ...f.view, warnings: ["theory/links.yaml：区域 reg_old 的字段 label 超过 200 字节，已跳过。"], skippedRecords: 1 };
  setup.footerDisclosure = "registry";
  await flushPromises();
  const panel = f.wrapper.get("#doc-registry-panel");
  expect(panel.text()).toContain("已读取 1 条，跳过 1 条");
  expect(panel.text()).toContain("reg_old");
  f.bridge.loadTheoryLinks.mockRejectedValueOnce(new Error("theory/links.yaml 格式或结构无效"));
  const retry = panel.findAll("button").find(button => button.text() === "重新读取")!;
  retry.element.focus();
  await retry.trigger("click");
  await flushPromises();
  const failed = f.wrapper.get("#doc-registry-panel");
  expect(failed.text()).toContain("读取失败");
  expect(failed.text()).toContain("重新读取");
  expect(failed.text()).not.toMatch(/已读取 \d+ 条/);
  expect(failed.text()).not.toContain("reg_old");
  expect(setup.registryLoadError).toBe("theory/links.yaml 格式或结构无效");
  expect(document.activeElement).toBe(retry.element);
  f.wrapper.unmount();
  document.body.innerHTML = "";
});

it("ignores a late component refresh response", async () => {
  const f = fixture();
  await flushPromises();
  const oldView = deferred<PanelView>();
  f.bridge.loadTheoryLinks
    .mockReturnValueOnce(oldView.promise)
    .mockResolvedValueOnce(makeView("code/new.py"));
  const setup = panelSetup(f.wrapper);
  const oldRefresh = setup.refreshLinks();
  const latestRefresh = setup.refreshLinks();
  await latestRefresh;
  await flushPromises();
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");
  oldView.resolve(f.view);
  await oldRefresh;
  await flushPromises();
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");
  f.wrapper.unmount();
});

it("ignores a late refresh failure after a newer registry succeeds", async () => {
  const f = fixture();
  await flushPromises();
  const oldFailure = deferred<PanelView>();
  f.bridge.loadTheoryLinks
    .mockReturnValueOnce(oldFailure.promise)
    .mockResolvedValueOnce(makeView("code/new.py"));
  const setup = panelSetup(f.wrapper);
  const oldRefresh = setup.refreshLinks();
  const latestRefresh = setup.refreshLinks();
  await latestRefresh;
  await flushPromises();
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");
  expect(setup.linksError).toBeNull();
  oldFailure.reject(new Error("old registry failed"));
  await oldRefresh;
  await flushPromises();
  expect(setup.linksError).toBeNull();
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");
  f.wrapper.unmount();
});

it("ignores a save failure that arrives after the project changes", async () => {
  const f = fixture();
  await flushPromises();
  const setup = panelSetup(f.wrapper);
  const pending = deferred<PanelView>();
  f.bridge.saveTheoryLinks.mockReturnValueOnce(pending.promise);
  const saving = setup.persistFile(setup.linksView!, setup.linksView!.file);
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  pending.reject(new Error("old save failed"));
  await saving;
  await flushPromises();
  expect(setup.registrySaveError).toBeNull();
  expect(setup.linksError).toBeNull();
  f.wrapper.unmount();
});

it("rejects saving a registry view that is no longer current", async () => {
  const f = fixture();
  await flushPromises();
  const setup = panelSetup(f.wrapper);
  const staleView = setup.linksView!;
  f.bridge.loadTheoryLinks.mockResolvedValueOnce(makeView("code/new.py"));
  await setup.refreshLinks();
  await flushPromises();
  expect(setup.linksView).not.toBe(staleView);
  const saved = await setup.persistFile(staleView, staleView.file);
  expect(saved).toBe(false);
  expect(f.bridge.saveTheoryLinks).not.toHaveBeenCalled();
  expect(setup.linksError).toBe("关联数据已更新，请重试。");
  f.wrapper.unmount();
});

it("drops an AI partition request when the project changes while reading its text", async () => {
  const f = fixture();
  await flushPromises();
  const documentText = deferred<string>();
  const setup = panelSetup(f.wrapper);
  const readText = vi.fn().mockReturnValue(documentText.promise);
  setup.reader = { documentText: readText };
  f.agent.state.prompt = "keep this prompt";
  const task = setup.askAgentForPartition();
  expect(readText).toHaveBeenCalledOnce();
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  f.state.theoryPath = "theory/b.md";
  f.state.theoryFile = { path: "theory/b.md", content: "Project B theory" };
  await flushPromises();
  documentText.resolve("Project A theory");
  await task;
  expect(f.agent.state.prompt).toBe("keep this prompt");
  expect(f.agent.send).not.toHaveBeenCalled();
  expect(setup.partitionBusy).toBe(false);
  f.wrapper.unmount();
});

it("drops an AI partition reply that finishes after the project changes", async () => {
  const f = fixture();
  await flushPromises();
  const setup = panelSetup(f.wrapper);
  setup.reader = { documentText: async () => "Project A theory" };
  const sent = deferred<void>();
  f.agent.send.mockImplementation(async () => {
    await sent.promise;
    f.agent.state.messages.push({
      role: "agent",
      text: '```json\n{"regions":[{"quote":"Project A theory","end_quote":"Project A theory","kind":"other","label":"A","summary":"A"}]}\n```',
    });
  });
  const task = setup.askAgentForPartition();
  await flushPromises();
  expect(f.agent.state.prompt).toContain("theory/a.md");
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  f.state.theoryPath = "theory/b.md";
  f.state.theoryFile = { path: "theory/b.md", content: "Project B theory" };
  await flushPromises();
  sent.resolve();
  await task;
  expect(setup.partitionDrafts).toBeNull();
  expect(setup.partitionBusy).toBe(false);
  f.wrapper.unmount();
});

it("clears a registry refresh error after a successful retry", async () => {
  const f = fixture();
  await flushPromises();
  const setup = panelSetup(f.wrapper);
  f.bridge.loadTheoryLinks.mockRejectedValueOnce(new Error("registry unavailable"));
  await setup.refreshLinks();
  await flushPromises();
  expect(setup.registryLoadError).toMatch(/registry unavailable/);
  expect(f.wrapper.get(".doc-registry-status").text()).toContain("关联文件读取失败");
  await f.wrapper.get('[aria-controls="doc-registry-panel"]').trigger("click");
  const retry = f.wrapper.get("#doc-registry-panel").findAll("button").find((button) => button.text() === "重新读取");
  expect(retry).toBeDefined();
  await retry!.trigger("click");
  await flushPromises();
  expect(setup.registryLoadError).toBeNull();
  expect(f.wrapper.find("#doc-registry-panel").exists()).toBe(false);
  f.wrapper.unmount();
});

it("clears project-scoped registry state synchronously when the project changes", async () => {
  const f = fixture();
  await flushPromises();
  const setup = panelSetup(f.wrapper);
  setup.codeResolutions = { lnk_a: { status: "stale", start: 1, end: 1 } };
  setup.staleLinkIds = new Set(["lnk_a"]);
  setup.linksError = "old project error";
  const next = deferred<PanelView>();
  f.bridge.loadTheoryLinks.mockReturnValueOnce(next.promise);
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  try {
    expect(setup.linksView).toBeNull();
    expect(setup.linksError).toBeNull();
    expect(setup.codeResolutions).toEqual({});
    expect(setup.staleLinkIds.size).toBe(0);
  } finally {
    next.resolve(f.view);
    await flushPromises();
    f.wrapper.unmount();
  }
});

it("offers enabled code rebinding for a stale anchor when replacement code is selected", async () => {
  const f = fixture();
  f.bridge.readProjectFile.mockResolvedValue({ content: "changed" });
  Object.assign(f.state, { codeSelection: { path: "code/a.py", startLine: 1, endLine: 1, text: "changed" } });
  await flushPromises();
  const setup = panelSetup(f.wrapper);
  setup.openLinkReview();
  await flushPromises();
  const button = f.wrapper.get('button[aria-label="重绑代码：code/a.py"]');
  expect(button.attributes("disabled")).toBeUndefined();
  f.wrapper.unmount();
});

it("does not navigate an old link after switching projects during the read", async () => {
  const f = fixture();
  await flushPromises();
  const read = deferred<{content: string}>();
  f.bridge.readProjectFile.mockReturnValueOnce(read.promise);
  const setup = panelSetup(f.wrapper);
  const task = setup.openRegistryLink(f.link);
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  await flushPromises();
  read.resolve({ content: "target" });
  await task;
  expect(f.navigation.openCode).not.toHaveBeenCalled();
  f.wrapper.unmount();
});

it("does not navigate from overview after switching projects during resolution", async () => {
  const f = fixture();
  await flushPromises();
  const read = deferred<{content: string}>();
  f.bridge.readProjectFile.mockReturnValueOnce(read.promise);
  const setup = panelSetup(f.wrapper);
  const task = setup.onOverviewSelectCode({ path: "code/a.py", line: 1 });
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  await flushPromises();
  read.resolve({ content: "target" });
  await task;
  expect(f.navigation.openCode).not.toHaveBeenCalled();
  f.wrapper.unmount();
});

it("does not export an old registry after switching projects during resolution", async () => {
  const f = fixture();
  await flushPromises();
  const read = deferred<{content: string}>();
  f.bridge.readProjectFile.mockReturnValueOnce(read.promise);
  const setup = panelSetup(f.wrapper);
  const task = setup.exportAlignment();
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  await flushPromises();
  read.resolve({ content: "target" });
  await task;
  expect(f.bridge.exportAlignment).not.toHaveBeenCalled();
  f.wrapper.unmount();
});

it("does not copy an old registry after switching projects during resolution", async () => {
  const f = fixture();
  await flushPromises();
  const read = deferred<{content: string}>();
  f.bridge.readProjectFile.mockReturnValueOnce(read.promise);
  const setup = panelSetup(f.wrapper);
  const task = setup.copyAlignment();
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  await flushPromises();
  read.resolve({ content: "target" });
  await task;
  expect(f.bridge.copyText).not.toHaveBeenCalled();
  f.wrapper.unmount();
});

it("locates a region on the first click while the footer disclosure is open", async () => {
  const f = fixture();
  await flushPromises();
  const setup = panelSetup(f.wrapper);
  const scrollToQuote = vi.fn(() => true);
  (setup.reader as unknown as { scrollToQuote: unknown }).scrollToQuote = scrollToQuote;
  setup.footerDisclosure = "registry";
  const openRegion = (setup as unknown as { openRegion: (region: unknown) => void }).openRegion;
  openRegion({ id: "reg_1", label: "Target", theory: { start: { text: "target passage" } } });
  await flushPromises();
  await flushPromises();
  expect(scrollToQuote).toHaveBeenCalledTimes(1);
  f.wrapper.unmount();
  document.body.innerHTML = "";
});
