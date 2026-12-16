import { mount } from "@vue/test-utils";
import { nextTick, ref } from "vue";
import { beforeEach, expect, it, vi } from "vitest";
import SourceEditor from "../SourceEditor.vue";
import { BridgeKey } from "../../lib/bridge";

const fake = vi.hoisted(() => {
  let action: { run: () => unknown } | null = null;
  let selection: { startLineNumber: number; endLineNumber: number; endColumn: number; positionLineNumber: number; isEmpty: () => boolean; getPosition?: () => { lineNumber: number; column: number } } = { startLineNumber: 3, endLineNumber: 5, endColumn: 2, positionLineNumber: 5, isEmpty: () => false };
  let model: { getValue: () => string; dispose: () => void } | null = null;
  let contextMenu: ((event: unknown) => void) | null = null;
  let keyDown: ((event: unknown) => void) | null = null;
  let creationOptions: { contextmenu?: boolean } | null = null;
  const disposeAction = vi.fn();
  const editor = {
    addAction: (value: { run: () => unknown }) => { action = value; return { dispose: disposeAction }; },
    getSelection: () => selection,
    getModel: () => model,
    updateOptions: vi.fn(),
    setModel: (value: typeof model) => { model = value; },
    createDecorationsCollection: () => ({ set() {}, clear() {} }),
    saveViewState: () => null,
    restoreViewState() {}, setPosition() {}, setScrollPosition() {},
    onContextMenu: (handler: (event: unknown) => void) => { contextMenu = handler; return { dispose() {} }; },
    onKeyDown: (handler: (event: unknown) => void) => { keyDown = handler; return { dispose() {} }; },
    getScrolledVisiblePosition: () => ({ top: 40, left: 60, height: 18 }),
    onDidChangeModelContent() {}, onDidChangeCursorSelection() {}, onDidScrollChange() {}, onDidLayoutChange() {}, dispose() {},
  };
  return { editor, disposeAction, setModel: (value: typeof model) => { model = value; }, getAction: () => action, setSelection: (value: typeof selection) => { selection = value; }, contextMenu: (event: unknown) => contextMenu?.(event), keyDown: (event: unknown) => keyDown?.(event), options: () => creationOptions, setOptions: (value: { contextmenu?: boolean }) => { creationOptions = value; } };
});
vi.mock("../../lib/monaco", () => ({ MONACO_THEME: "heron-workbench", monaco: {
  Range: class {},
  editor: {
    createModel: (content: string) => ({ getValue: () => content, getValueInRange: () => "selected", dispose() {} }),
    create: (_host: HTMLElement, options: { model: Parameters<typeof fake.setModel>[0]; contextmenu?: boolean }) => { fake.setOptions(options); fake.setModel(options.model); return fake.editor; },
  },
} }));

beforeEach(() => {
  fake.disposeAction.mockClear();
  fake.setSelection({ startLineNumber: 3, endLineNumber: 5, endColumn: 2, positionLineNumber: 5, isEmpty: () => false });
});

it("emits a shared context menu request for a real mouse selection", () => {
  const preventDefault = vi.fn();
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "project" },
    global: { provide: { [BridgeKey as symbol]: { copyText: vi.fn() } } },
  });
  fake.contextMenu({ event: { posx: 180, posy: 90, preventDefault } });
  expect(preventDefault).toHaveBeenCalledOnce();
  expect(wrapper.emitted("contextmenu")).toEqual([[{ x: 180, y: 90 }]]);
  wrapper.unmount();
});

it("leaves an empty-selection right click to Monaco's native context menu", () => {
  const preventDefault = vi.fn();
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "project" },
    global: { provide: { [BridgeKey as symbol]: { copyText: vi.fn() } } },
  });
  expect(fake.options()?.contextmenu).toBe(true);
  fake.setSelection({ startLineNumber: 3, endLineNumber: 3, endColumn: 2, positionLineNumber: 3, isEmpty: () => true });
  fake.contextMenu({ event: { posx: 180, posy: 90, preventDefault } });
  expect(preventDefault).not.toHaveBeenCalled();
  expect(wrapper.emitted("contextmenu")).toBeUndefined();
  wrapper.unmount();
});

it("opens the custom menu with the ContextMenu key and leaves a collapsed cursor native", () => {
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "project" },
    global: { provide: { [BridgeKey as symbol]: { copyText: vi.fn() } } },
  });
  fake.setSelection({ startLineNumber: 3, endLineNumber: 5, endColumn: 2, positionLineNumber: 5, isEmpty: () => false, getPosition: () => ({ lineNumber: 5, column: 2 }) });
  const preventDefault = vi.fn();
  fake.keyDown({ browserEvent: { key: "ContextMenu", shiftKey: false }, preventDefault });
  expect(preventDefault).toHaveBeenCalledOnce();
  expect(wrapper.emitted("contextmenu")).toHaveLength(1);
  fake.setSelection({ startLineNumber: 3, endLineNumber: 3, endColumn: 2, positionLineNumber: 3, isEmpty: () => true });
  const emptyPreventDefault = vi.fn();
  fake.keyDown({ browserEvent: { key: "ContextMenu", shiftKey: false }, preventDefault: emptyPreventDefault });
  expect(emptyPreventDefault).not.toHaveBeenCalled();
  expect(wrapper.emitted("contextmenu")).toHaveLength(1);
  wrapper.unmount();
});

it("opens the code selection menu with Shift+F10", () => {
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "project" },
    global: { provide: { [BridgeKey as symbol]: { copyText: vi.fn() } } },
  });
  fake.setSelection({ startLineNumber: 3, endLineNumber: 5, endColumn: 2, positionLineNumber: 5, isEmpty: () => false, getPosition: () => ({ lineNumber: 5, column: 2 }) });
  const preventDefault = vi.fn();
  const initialSelections = wrapper.emitted("selection")?.length ?? 0;
  fake.keyDown({ browserEvent: { key: "F10", shiftKey: true }, preventDefault });
  expect(preventDefault).toHaveBeenCalledOnce();
  expect(wrapper.emitted("selection")).toHaveLength(initialSelections + 1);
  expect(wrapper.emitted("contextmenu")).toHaveLength(1);
  wrapper.unmount();
});

it("does not reopen an old code selection with Shift+F10 on a collapsed cursor", () => {
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "project" },
    global: { provide: { [BridgeKey as symbol]: { copyText: vi.fn() } } },
  });
  fake.setSelection({ startLineNumber: 3, endLineNumber: 3, endColumn: 2, positionLineNumber: 3, isEmpty: () => true });
  expect(() => fake.keyDown({ browserEvent: { key: "F10", shiftKey: true }, preventDefault: vi.fn() })).not.toThrow();
  expect(wrapper.emitted("contextmenu")).toBeUndefined();
  wrapper.unmount();
});

it("disposes the Monaco action when the editor unmounts", () => {
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "project" },
    global: { provide: { [BridgeKey as symbol]: { copyText: vi.fn() } } },
  });
  wrapper.unmount();
  expect(fake.disposeAction).toHaveBeenCalledOnce();
});

it("copies the active selection as a project-relative code location", async () => {
  const copyText = vi.fn().mockResolvedValue(undefined);
  const wrapper = mount(SourceEditor, {
    props: { path: "code/train.py", content: "a\nb\nc\nd\ne", openPaths: ["code/train.py"], projectRoot: "project" },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  expect(fake.getAction()).not.toBeNull();
  await fake.getAction()!.run();
  expect(copyText).toHaveBeenCalledWith("code/train.py:L3-L5");
  wrapper.unmount();
});

it("uses the cursor line for an empty selection and excludes a trailing column-one line", async () => {
  const copyText = vi.fn().mockResolvedValue(undefined);
  const wrapper = mount(SourceEditor, {
    props: { path: "代码/训练.py", content: "甲\n😀\n丙\n丁\n戊", openPaths: ["代码/训练.py"], projectRoot: "project" },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  fake.setSelection({ startLineNumber: 4, endLineNumber: 4, endColumn: 2, positionLineNumber: 4, isEmpty: () => true });
  await fake.getAction()!.run();
  expect(copyText).toHaveBeenLastCalledWith("代码/训练.py:L4-L4");
  // Monaco exposes normalized start/end even when the active position is at the start.
  fake.setSelection({ startLineNumber: 2, endLineNumber: 5, endColumn: 1, positionLineNumber: 2, isEmpty: () => false });
  await fake.getAction()!.run();
  expect(copyText).toHaveBeenLastCalledWith("代码/训练.py:L2-L4");
  wrapper.unmount();
});

it("copies the current file after switching and refuses stale project state", async () => {
  const copyText = vi.fn().mockResolvedValue(undefined);
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py", "code/b.py"], projectRoot: "first" },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  await wrapper.setProps({ path: "code/b.py", content: "b" });
  await fake.getAction()!.run();
  expect(copyText).toHaveBeenLastCalledWith("code/b.py:L3-L5");
  await wrapper.setProps({ projectRoot: "second" });
  await fake.getAction()!.run();
  expect(copyText).toHaveBeenCalledTimes(1);
  wrapper.unmount();
  const next = mount(SourceEditor, {
    props: { path: "code/新.py", content: "c", openPaths: ["code/新.py"], projectRoot: "second" },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  await fake.getAction()!.run();
  expect(copyText).toHaveBeenLastCalledWith("code/新.py:L3-L5");
  next.unmount();
});

it("does not show an old copy result after switching files", async () => {
  let finish!: () => void;
  const copyText = vi.fn(() => new Promise<void>((resolve) => { finish = resolve; }));
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py", "code/b.py"], projectRoot: "first" },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  const pending = fake.getAction()!.run();
  await wrapper.setProps({ path: "code/b.py", content: "b" });
  finish();
  await pending;
  expect(wrapper.find('[role="status"]').exists()).toBe(false);
  wrapper.unmount();
});

it.each(["success", "failure"] as const)("ignores an old %s after A → B → A", async (result) => {
  let resolve!: () => void;
  let reject!: (error: Error) => void;
  const copyText = vi.fn(() => new Promise<void>((done, fail) => { resolve = done; reject = fail; }));
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py", "code/b.py"], projectRoot: "first" },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  const pending = fake.getAction()!.run();
  await wrapper.setProps({ path: "code/b.py", content: "b" });
  await wrapper.setProps({ path: "code/a.py", content: "a" });
  if (result === "success") resolve(); else reject(new Error("old failure"));
  await pending;
  await wrapper.vm.$nextTick();
  expect(wrapper.find('[role="status"]').exists()).toBe(false);
  wrapper.unmount();
});

it.each(["success", "failure"] as const)("ignores copy %s after unmount", async (result) => {
  let resolve!: () => void;
  let reject!: (error: Error) => void;
  const copyText = vi.fn(() => new Promise<void>((done, fail) => { resolve = done; reject = fail; }));
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "first" },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  const pending = fake.getAction()!.run();
  wrapper.unmount();
  if (result === "success") resolve(); else reject(new Error("late failure"));
  await pending;
  expect(fake.disposeAction).toHaveBeenCalledOnce();
});

it("refuses a stale file while workspace switches project or selected path", async () => {
  const copyText = vi.fn().mockResolvedValue(undefined);
  const current = { root: "first", selected: "code/a.py", file: "code/a.py", loading: false };
  const canCopyLocation = (path: string, root: string) =>
    current.root === root && current.selected === path && current.file === path && !current.loading;
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "first", canCopyLocation },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  current.selected = "code/b.py";
  current.loading = true;
  await fake.getAction()!.run();
  current.root = "second";
  current.selected = "code/a.py";
  current.loading = false;
  await fake.getAction()!.run();
  expect(copyText).not.toHaveBeenCalled();
  wrapper.unmount();
});

it("ignores completion after the workspace selects A → B → A before the file prop changes", async () => {
  let finish!: () => void;
  let generation = 1;
  const copyText = vi.fn(() => new Promise<void>((resolve) => { finish = resolve; }));
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "first", copyContextGeneration: () => generation },
    global: { provide: { [BridgeKey as symbol]: { copyText } } },
  });
  const pending = fake.getAction()!.run();
  generation++;
  generation++;
  finish();
  await pending;
  await wrapper.vm.$nextTick();
  expect(wrapper.find('[role="status"]').exists()).toBe(false);
  wrapper.unmount();
});

it("keeps successful copy feedback through unrelated context changes and clears it on path change", async () => {
  const generation = ref(1);
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py", "code/b.py"], projectRoot: "first", copyContextGeneration: () => generation.value },
    global: { provide: { [BridgeKey as symbol]: { copyText: vi.fn().mockResolvedValue(undefined) } } },
  });
  await fake.getAction()!.run();
  await nextTick();
  expect(wrapper.get('[role="status"]').text()).toBe("已复制代码位置。");
  generation.value++;
  await nextTick();
  expect(wrapper.get('[role="status"]').text()).toBe("已复制代码位置。");
  await wrapper.setProps({ path: "code/b.py", content: "b" });
  expect(wrapper.find('[role="status"]').exists()).toBe(false);
  wrapper.unmount();
});

it("shows a copy failure through the status feedback", async () => {
  const wrapper = mount(SourceEditor, {
    props: { path: "code/a.py", content: "a", openPaths: ["code/a.py"], projectRoot: "first" },
    global: { provide: { [BridgeKey as symbol]: { copyText: vi.fn().mockRejectedValue(new Error("clipboard unavailable")) } } },
  });
  await fake.getAction()!.run();
  await wrapper.vm.$nextTick();
  expect(wrapper.get('[role="status"]').text()).toContain("复制失败：clipboard unavailable");
  wrapper.unmount();
});
