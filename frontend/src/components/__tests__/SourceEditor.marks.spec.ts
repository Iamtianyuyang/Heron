import { mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import SourceEditor from "../SourceEditor.vue";

const fake = vi.hoisted(() => {
  const state = { content: "", marks: [] as number[] };
  const model = {
    getValue: () => state.content,
    setValue: (value: string) => { state.content = value; state.marks = []; },
    dispose: () => {},
  };
  const collection = { set: (marks: { range: { startLineNumber: number } }[]) => { state.marks = marks.map((mark) => mark.range.startLineNumber); }, clear: () => { state.marks = []; } };
  const editor = {
    getModel: () => model, setModel: () => {}, createDecorationsCollection: () => collection,
    saveViewState: () => null, restoreViewState: () => {}, getSelection: () => null,
    onDidChangeCursorSelection: () => {}, setPosition: () => {}, setScrollPosition: () => {}, dispose: () => {},
  };
  return { state, model, editor };
});
vi.mock("../../lib/monaco", () => ({ monaco: {
  Range: class { constructor(public startLineNumber: number) {} },
  editor: { createModel: (content: string) => { fake.state.content = content; return fake.model; }, create: () => fake.editor },
} }));

it("reapplies moved marks after the same model receives new content", async () => {
  const wrapper = mount(SourceEditor, { props: {
    path: "code/a.py", content: "target", openPaths: ["code/a.py"], projectRoot: "fixture",
    marks: [{ id: "link", path: "code/a.py", start: 1, end: 1, tone: 0 }],
  } });
  expect(fake.state.marks).toEqual([1]);
  await wrapper.setProps({ content: "added\ntarget", marks: [{ id: "link", path: "code/a.py", start: 2, end: 2, tone: 0 }] });
  expect(fake.state.marks).toEqual([2]);
  await wrapper.setProps({ content: "changed", marks: [] });
  expect(fake.state.marks).toEqual([]);
  wrapper.unmount();
});
