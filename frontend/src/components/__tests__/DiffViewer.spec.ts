import { mount } from "@vue/test-utils";
import { beforeEach, expect, it, vi } from "vitest";
import DiffViewer from "../DiffViewer.vue";

const fake = vi.hoisted(() => {
  const original = {
    value: "a = 1\n",
    setValue: vi.fn(function (this: { value: string }, value: string) { this.value = value; }),
    getValue() { return this.value; },
    dispose: vi.fn(),
  };
  const modified = {
    value: "a = 2\n",
    setValue: vi.fn(function (this: { value: string }, value: string) { this.value = value; }),
    getValue() { return this.value; },
    dispose: vi.fn(),
  };
  let modelIndex = 0;
  const createModel = vi.fn((content: string) => { const target = modelIndex++ % 2 === 0 ? original : modified; target.value = content; return target; });
  const setModelLanguage = vi.fn();
  const setModel = vi.fn();
  const releaseDiff = vi.fn();
  const createViewModel=vi.fn((model:unknown)=>({model,dispose:releaseDiff}));
  const editor = { setModel, createViewModel, dispose: vi.fn() };
  const plainSetModel = vi.fn();
  const plainEditor = { setModel: plainSetModel, dispose: vi.fn() };
  const create = vi.fn((_host: HTMLElement, options: { model: unknown }) => { void options; return plainEditor; });
  const createDiffEditor = vi.fn(() => editor);
  return { original, modified, releaseDiff, createModel, resetModels() { modelIndex = 0; }, create, plainSetModel, plainEditor, createDiffEditor, setModelLanguage, setModel, editor };
});
vi.mock("../../lib/monaco", () => ({ MONACO_THEME: "heron-workbench", monaco: { editor: {
  createModel: fake.createModel,
  create: fake.create,
  createDiffEditor: fake.createDiffEditor,
  setModelLanguage: fake.setModelLanguage,
} } }));

beforeEach(() => {
  fake.original.value = "a = 1\n";
  fake.modified.value = "a = 2\n";
  fake.original.dispose.mockClear();
  fake.modified.dispose.mockClear();
  fake.editor.dispose.mockClear();
  fake.releaseDiff.mockClear();
  fake.editor.createViewModel.mockClear();
  fake.plainEditor.dispose.mockClear();
  fake.createModel.mockClear();
  fake.resetModels();
  fake.create.mockClear();
  fake.createDiffEditor.mockClear();
  fake.plainSetModel.mockClear();
  fake.setModelLanguage.mockClear();
  fake.setModel.mockClear();
});

it("cancels the worker comparison before disposing its text models",()=>{
  const wrapper = mount(DiffViewer, { props: { path:"a.py",original:"x = 1",modified:"x = 2" } });
  wrapper.unmount();
  expect(fake.editor.createViewModel).toHaveBeenCalledWith({original:fake.original,modified:fake.modified});
  expect(fake.releaseDiff).toHaveBeenCalledOnce();
  expect(fake.releaseDiff.mock.invocationCallOrder[0]).toBeLessThan(fake.original.dispose.mock.invocationCallOrder[0]);
  expect(fake.releaseDiff.mock.invocationCallOrder[0]).toBeLessThan(fake.modified.dispose.mock.invocationCallOrder[0]);
});

it("renders a new file as added content without a deleted original pane", () => {
  const wrapper = mount(DiffViewer, { props: { path: "src/new.py", original: "", modified: "# new\n", newFile: true } });
  expect(fake.create).toHaveBeenCalledTimes(1);
  expect(fake.createDiffEditor).not.toHaveBeenCalled();
  expect(fake.create.mock.calls[0][1].model).toBe(fake.modified);
  expect(fake.modified.getValue()).toBe("# new\n");
  expect(fake.original.getValue()).toBe("");
  expect(wrapper.get(".diff-new-file-badge").text()).toBe("新增文件");
  expect((wrapper.get(".diff-viewer").element as HTMLElement).style.height).toBe("64px");
  wrapper.unmount();
});

it("renders an existing empty file as added-only without calling it a new file", () => {
  const wrapper = mount(DiffViewer, { props: { path: "src/empty.py", original: "", modified: "# new", newFile: false } });
  expect(fake.create).toHaveBeenCalledTimes(1);
  expect(fake.createDiffEditor).not.toHaveBeenCalled();
  expect(fake.original.getValue()).toBe("");
  expect(fake.create.mock.calls[0][1]).toMatchObject({ readOnly: true, domReadOnly: true, ariaLabel: "新增内容预览" });
  expect(wrapper.find(".diff-new-file-badge").exists()).toBe(false);
  wrapper.unmount();
});

it("switches between new-file and diff rendering without keeping stale content", async () => {
  const wrapper = mount(DiffViewer, { props: { path: "src/a.py", original: "a = 1\n", modified: "a = 2\n", newFile: false } });
  await wrapper.setProps({ path: "src/new.py", original: "", modified: "# new\n", newFile: true });
  expect(fake.create).toHaveBeenCalledTimes(1);
  expect(fake.editor.dispose).toHaveBeenCalled();
  expect(fake.create.mock.calls[0][1].model).toBe(fake.modified);
  expect(fake.modified.getValue()).toBe("# new\n");
  expect(fake.original.getValue()).toBe("");
  await wrapper.setProps({ path: "src/b.py", original: "b = 1\n", modified: "b = 2\n", newFile: false });
  expect(fake.createDiffEditor).toHaveBeenCalledTimes(2);
  expect(fake.plainEditor.dispose).toHaveBeenCalled();
  expect(fake.original.getValue()).toBe("b = 1\n");
  wrapper.unmount();
});

it("reuses the added-only editor when switching between new files", async () => {
  const wrapper = mount(DiffViewer, { props: { path: "src/a.py", original: "", modified: "first", newFile: true } });
  await wrapper.setProps({ path: "src/b.py", modified: "second", newFile: true });
  expect(fake.create).toHaveBeenCalledTimes(1);
  expect(fake.createModel).toHaveBeenCalledTimes(2);
  expect(fake.createDiffEditor).not.toHaveBeenCalled();
  expect(fake.modified.getValue()).toBe("second");
  wrapper.unmount();
  expect(fake.plainEditor.dispose).toHaveBeenCalledOnce();
  expect(fake.original.dispose).toHaveBeenCalledOnce();
  expect(fake.modified.dispose).toHaveBeenCalledOnce();
});

it("switches when only newFile changes and disposes the active editor and both models", async () => {
  const wrapper = mount(DiffViewer, { props: { path: "src/a.py", original: "old", modified: "new", newFile: false } });
  expect(fake.createDiffEditor).toHaveBeenCalledTimes(1);
  await wrapper.setProps({ newFile: true });
  expect(fake.create).toHaveBeenCalledTimes(1);
  expect(fake.createDiffEditor).toHaveBeenCalledTimes(1);
  await wrapper.setProps({ newFile: false });
  expect(fake.createDiffEditor).toHaveBeenCalledTimes(2);
  wrapper.unmount();
  expect(fake.editor.dispose).toHaveBeenCalledTimes(2);
  expect(fake.plainEditor.dispose).toHaveBeenCalledOnce();
  expect(fake.original.dispose).toHaveBeenCalledOnce();
  expect(fake.modified.dispose).toHaveBeenCalledOnce();
});

it("reuses diff models and clears the old original when switching cards", async () => {
  const wrapper = mount(DiffViewer, { props: { path: "src/a.py", original: "a = 1\n", modified: "a = 2\n" } });
  expect(fake.createDiffEditor).toHaveBeenCalledTimes(1);
  await wrapper.setProps({ path: "src/new.py", original: "", modified: "# new\n" });
  expect(fake.createDiffEditor).toHaveBeenCalledTimes(1);
  expect(fake.original.setValue).toHaveBeenCalledWith("");
  expect(fake.modified.setValue).toHaveBeenCalledWith("# new\n");
  expect(fake.setModelLanguage).toHaveBeenCalledWith(fake.original, "python");
  wrapper.unmount();
});
