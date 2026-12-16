import { flushPromises, mount } from "@vue/test-utils";
import { nextTick, reactive } from "vue";
import { expect, it, vi } from "vitest";
import SourcePanel from "../SourcePanel.vue";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";

const fake = vi.hoisted(() => {
  let action: { run: () => Promise<void> } | null = null;
  let model: { getValue: () => string; dispose: () => void } | null = null;
  const editor = {
    addAction(value: { run: () => Promise<void> }) { action = value; return { dispose() {} }; },
    getSelection: () => ({ startLineNumber: 1, endLineNumber: 1, endColumn: 1, positionLineNumber: 1, isEmpty: () => true }),
    getModel: () => model,
    setModel(value: typeof model) { model = value; },
    createDecorationsCollection: () => ({ set() {}, clear() {} }),
    saveViewState: () => null, restoreViewState() {}, setPosition() {}, setScrollPosition() {},
    onDidChangeModelContent() {}, onDidChangeCursorSelection() {}, onDidScrollChange() {}, onDidLayoutChange() {}, onContextMenu() {}, onKeyDown() {}, dispose() {},
  };
  return { editor, getAction: () => action, setModel: (value: typeof model) => { model = value; } };
});
vi.mock("../../lib/monaco", () => ({ MONACO_THEME: "heron-workbench", monaco: {
  Range: class {},
  editor: {
    createModel: (content: string) => ({ getValue: () => content, setValue: (value: string) => { content = value; }, getValueInRange: () => "", dispose() {} }),
    create: (_host: HTMLElement, options: { model: Parameters<typeof fake.setModel>[0] }) => { fake.setModel(options.model); return fake.editor; },
  },
} }));
vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });

it("clears A's copy notice as soon as slow-loading B is selected, but retains it during a same-file refresh", async () => {
  const state = reactive({
    project: { root: "project-a", codeRoots: ["code"] }, selectedPath: "code/a.py",
    openPaths: ["code/a.py", "code/b.py"], file: { path: "code/a.py", content: "A" },
    fileLoading: false, treeLoading: false, activeLine: 1, codeSelection: null,
    theoryPaths: [], theoryPath: null, tree: null,
  });
  const wrapper = mount(SourcePanel, {
    props: { embedded: true },
    global: { provide: {
      [WorkspaceKey]: { state, setActiveLine: vi.fn(), setCodeSelection: vi.fn() },
      [BridgeKey]: { copyText: vi.fn().mockResolvedValue(undefined) },
    }, stubs: { TheoryPanel: true } },
  });
  await flushPromises();
  await vi.waitFor(() => expect(fake.getAction()).not.toBeNull());
  await fake.getAction()!.run();
  await nextTick();
  expect(wrapper.get('.copy-notice').text()).toBe('已复制代码位置。');
  state.fileLoading = true;
  await nextTick();
  expect(wrapper.get('.copy-notice').text()).toBe('已复制代码位置。');
  state.file = { path: 'code/a.py', content: 'A refreshed' };
  state.fileLoading = false;
  await nextTick();
  expect(wrapper.get('.copy-notice').text()).toBe('已复制代码位置。');
  state.selectedPath = 'code/b.py';
  state.fileLoading = true;
  await nextTick();
  expect(state.file.path).toBe('code/a.py'); // B has not finished loading.
  expect(wrapper.find('.copy-notice').exists()).toBe(false);
  state.selectedPath = 'code/a.py';
  state.fileLoading = false;
  await fake.getAction()!.run();
  await nextTick();
  expect(wrapper.get('.copy-notice').text()).toBe('已复制代码位置。');
  state.project = { root: 'project-b', codeRoots: ['code'] };
  state.treeLoading = true;
  await nextTick();
  expect(wrapper.find('.copy-notice').exists()).toBe(false);
  wrapper.unmount();
});
