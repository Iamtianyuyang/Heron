import { flushPromises, shallowMount } from "@vue/test-utils";
import { reactive, ref } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import TheoryPanel from "../TheoryPanel.vue";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { NavigationKey } from "../../composables/useNavigation";
import { BridgeKey } from "../../lib/bridge";

vi.mock("../../lib/monaco", () => ({ monaco: { editor: { getEditors: () => [] } } }));

afterEach(() => localStorage.clear());

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

function fixture() {
  vi.stubGlobal("CSS", {});
  const quote = { text: "Theory", prefix: "", suffix: "", ordinal: 1, hash: "" };
  const link = {
    id: "lnk_a", regionId: null, muted: false, role: "implements", note: "",
    theory: { path: "theory/a.md", heading: [], quote },
    code: { path: "code/a.py", start: 1, end: 1, snippet: "target", hash: "", language: null, symbol: null },
  };
  const view = { file: { regions: [], links: [link], evidence: [] }, hash: "x" };
  const state = reactive({ project: { root: "project-a", codeRoots: ["code"] }, theoryPath: "theory/a.md", theoryFile: { path: "theory/a.md", content: "Theory" }, theoryBinary: null, theoryLoading: false, tree: null, file: null, selectedPath: null, activeLine: 1, codeSelection: null, theoryPaths: ["theory/a.md"] });
  const navigation = { openCode: vi.fn(), codeJump: ref(null) };
  const bridge = { loadTheoryLinks: vi.fn().mockResolvedValue(view), readProjectFile: vi.fn().mockResolvedValue({ content: "target" }), copyText: vi.fn(), exportAlignment: vi.fn() };
  const wrapper = shallowMount(TheoryPanel, { global: {
    provide: { [WorkspaceKey]: { state, setActiveLine: vi.fn() }, [NavigationKey]: navigation, [BridgeKey]: bridge },
    stubs: { DocReader: { template: "<div />", methods: { quoteResolves: () => true, setSelectedRegion: () => {} } } },
  } });
  return { state, bridge, navigation, view, link, wrapper };
}

it("does not let a late refresh from the same project replace a newer registry", async () => {
  const f = fixture();
  await flushPromises();
  const read = deferred<{content: string}>();
  f.bridge.readProjectFile.mockReturnValueOnce(read.promise);
  const setup = (f.wrapper.vm.$ as unknown as { setupState: { openRegistryLink: (link: typeof f.link) => Promise<void> } }).setupState;
  const task = setup.openRegistryLink(f.link);
  const refresh = f.bridge.loadTheoryLinks();
  read.resolve({ content: "target" });
  await task;
  await refresh;
  expect(f.navigation.openCode).not.toHaveBeenCalled();
  f.wrapper.unmount();
});

it("offers enabled code rebinding for a stale anchor when replacement code is selected", async () => {
  const f = fixture();
  f.bridge.readProjectFile.mockResolvedValue({ content: "changed" });
  Object.assign(f.state, { codeSelection: { path: "code/a.py", startLine: 1, endLine: 1, text: "changed" } });
  await flushPromises();
  const setup = (f.wrapper.vm.$ as unknown as { setupState: { openLinkReview: () => void } }).setupState;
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
  const setup = (f.wrapper.vm.$ as unknown as { setupState: { openRegistryLink: (link: typeof f.link) => Promise<void> } }).setupState;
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
  const setup = (f.wrapper.vm.$ as unknown as { setupState: { onOverviewSelectCode: (target: { path: string; line: number }) => Promise<void> } }).setupState;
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
  const setup = (f.wrapper.vm.$ as unknown as { setupState: { exportAlignment: () => Promise<void> } }).setupState;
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
  const setup = (f.wrapper.vm.$ as unknown as { setupState: { copyAlignment: () => Promise<void> } }).setupState;
  const task = setup.copyAlignment();
  f.state.project = { root: "project-b", codeRoots: ["code"] };
  await flushPromises();
  read.resolve({ content: "target" });
  await task;
  expect(f.bridge.copyText).not.toHaveBeenCalled();
  f.wrapper.unmount();
});
