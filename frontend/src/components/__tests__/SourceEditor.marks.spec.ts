import { mount } from "@vue/test-utils";
import { beforeEach, expect, it, vi } from "vitest";
import SourceEditor from "../SourceEditor.vue";

const fake = vi.hoisted(() => {
  const state = { marks: [] as number[], collectionCreations: 0 };
  function model(content: string) {
    return {
      content,
      getValue() { return this.content; },
      getLineCount() { return this.content.split("\n").length; },
      getLineMaxColumn(line: number) { return this.content.split("\n")[line - 1].length + 1; },
      setValue(value: string) {
        this.content = value;
        state.marks = [];
      },
      dispose() {},
    };
  }
  let activeModel: ReturnType<typeof model> | null = null;
  const collection = {
    set(marks: { range: { startLineNumber: number } }[]) {
      state.marks = marks.map((mark) => mark.range.startLineNumber);
    },
    clear() { state.marks = []; },
  };
  const editor = {
    addAction: () => ({ dispose() {} }),
    getModel: () => activeModel,
    setModel: (next: ReturnType<typeof model>) => { activeModel = next; },
    createDecorationsCollection: () => {
      state.collectionCreations += 1;
      return collection;
    },
    saveViewState: () => null,
    restoreViewState: () => {},
    getSelection: () => null,
    onDidChangeCursorSelection: () => {},
    onDidChangeModelContent: () => {},
    updateOptions: vi.fn(),
    onContextMenu: () => ({ dispose() {} }),
    onKeyDown: () => ({ dispose() {} }),
    onDidScrollChange: () => ({ dispose() {} }),
    onDidLayoutChange: () => ({ dispose() {} }),
    getScrolledVisiblePosition: () => ({ top: 30, left: 5, height: 22 }),
    getLayoutInfo: () => ({ height: 500, contentLeft: 15 }),
    getTopForLineNumber: () => 210,
    getBottomForLineNumber: () => 232,
    getScrollLeft: () => 10,
    getScrollTop: () => 180,
    getDomNode: () => document.createElement("div"),
    setPosition: () => {},
    setScrollPosition: () => {},
    dispose: () => {},
  };
  return {
    state,
    editor,
    model,
    activate: (next: ReturnType<typeof model>) => { activeModel = next; },
  };
});
vi.mock("../../lib/monaco", () => ({ MONACO_THEME: "heron-workbench", monaco: {
  Range: class { constructor(public startLineNumber: number) {} },
  editor: {
    createModel: (content: string) => fake.model(content),
    create: (_host: HTMLElement, options: { model: ReturnType<typeof fake.model> }) => {
      fake.activate(options.model);
      return fake.editor;
    },
  },
} }));

beforeEach(() => {
  fake.state.marks = [];
  fake.state.collectionCreations = 0;
});

it("reapplies unchanged marks after only the same-file content changes", async () => {
  const marks = [{ id: "link", path: "code/a.py", start: 1, end: 1, tone: 0 }];
  const wrapper = mount(SourceEditor, { props: {
    path: "code/a.py", content: "target", openPaths: ["code/a.py"], projectRoot: "fixture", marks,
  } });
  expect(fake.state.marks).toEqual([1]);
  await wrapper.setProps({ content: "added\ntarget" });
  expect(fake.state.marks).toEqual([1]);
  wrapper.unmount();
});

it("applies decorations only for the newly active file", async () => {
  const marks = [
    { id: "old", path: "code/a.py", start: 1, end: 1, tone: 0 },
    { id: "new", path: "code/b.py", start: 5, end: 5, tone: 1 },
  ];
  const wrapper = mount(SourceEditor, { props: {
    path: "code/a.py", content: "first", openPaths: ["code/a.py", "code/b.py"], projectRoot: "fixture", marks,
  } });
  expect(fake.state.marks).toEqual([1]);
  await wrapper.setProps({ path: "code/b.py", content: "second" });
  expect(fake.state.marks).toEqual([5]);
  wrapper.unmount();
});

it("reuses one decorations collection across repeated flushes", async () => {
  const marks = [{ id: "link", path: "code/a.py", start: 1, end: 1, tone: 0 }];
  const wrapper = mount(SourceEditor, { props: {
    path: "code/a.py", content: "target", openPaths: ["code/a.py"], projectRoot: "fixture", marks,
  } });
  expect(fake.state.collectionCreations).toBe(1);
  await wrapper.setProps({ marks: [{ ...marks[0], start: 2, end: 2 }] });
  await wrapper.setProps({ content: "target\nnext" });
  await wrapper.setProps({ marks: [{ ...marks[0], start: 2, end: 2 }] });
  expect(fake.state.collectionCreations).toBe(1);
  expect(fake.state.marks).toEqual([2]);
  wrapper.unmount();
});

it("includes the last wrapped row when measuring a linked code line", () => {
  const wrapper = mount(SourceEditor, { props: {
    path: "code/long.py", content: "x".repeat(160), openPaths: ["code/long.py"], projectRoot: "fixture", marks: [],
  } });
  const columns = vi.spyOn(fake.editor, "getScrolledVisiblePosition");
  const bottom = vi.spyOn(fake.editor, "getBottomForLineNumber").mockReturnValue(276);
  const api = wrapper.vm as unknown as {
    getLineAnchor(line: number): { height: number };
    getRangeAnchor(start:number,end:number,code?:{startColumn:number;endColumn:number}): {
      start: {height:number;top:number}; end: {height:number;top:number};
    };
  };
  try {
    expect(api.getLineAnchor(1).height).toBe(66);
    expect(api.getRangeAnchor(1,1).start.height).toBe(66);
    expect(columns).not.toHaveBeenCalled();
    api.getRangeAnchor(1,1,{startColumn:11,endColumn:13});
    expect(columns).toHaveBeenCalledTimes(2);
  } finally {
    columns.mockRestore();
    bottom.mockRestore();
    wrapper.unmount();
  }
});

it("exposes a viewport line anchor for connector tracking", () => {
  const wrapper = mount(SourceEditor, { props: {
    path: "code/a.py", content: "target", openPaths: ["code/a.py"], projectRoot: "fixture",
    marks: [],
  } });
  const api = wrapper.vm as unknown as {
    getLineAnchor: (line: number) => {
      top: number;
      height: number;
      visible: boolean;
      side: string | null;
      viewportTop: number;
      viewportBottom: number;
    };
  };
  expect(api.getLineAnchor(3)).toEqual({
    top: 30,
    left: 5,
    height: 22,
    visible: true,
    side: null,
    viewportTop: 0,
    viewportBottom: 0,
  });
  wrapper.unmount();
});
