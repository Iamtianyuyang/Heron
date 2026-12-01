import { mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";

const fake = vi.hoisted(() => {
  const original = { value: "a = 1\n", setValue: vi.fn(function (this: { value: string }, value: string) { this.value = value; }), getValue() { return this.value; }, dispose: vi.fn() };
  const modified = { value: "a = 2\n", setValue: vi.fn(function (this: { value: string }, value: string) { this.value = value; }), getValue() { return this.value; }, dispose: vi.fn() };
  const createModel = vi.fn((content: string) => content.startsWith("a = 2") ? modified : original);
  const setModelLanguage = vi.fn();
  const setModel = vi.fn();
  const editor = { setModel, dispose: vi.fn() };
  const createDiffEditor = vi.fn(() => editor);
  return { original, modified, createModel, createDiffEditor, setModelLanguage, setModel };
});
vi.mock("../../lib/monaco", () => ({ monaco: { editor: {
  createModel: fake.createModel,
  createDiffEditor: fake.createDiffEditor,
  setModelLanguage: fake.setModelLanguage,
} } }));

it("reuses diff models and clears the old original when switching cards", async () => {
  const DiffViewer = (await import("../DiffViewer.vue")).default;
  const wrapper = mount(DiffViewer, { props: { path: "src/a.py", original: "a = 1\n", modified: "a = 2\n" } });
  expect(fake.createDiffEditor).toHaveBeenCalledTimes(1);
  await wrapper.setProps({ path: "src/new.py", original: "", modified: "# new\n" });
  expect(fake.createDiffEditor).toHaveBeenCalledTimes(1);
  expect(fake.original.setValue).toHaveBeenCalledWith("");
  expect(fake.modified.setValue).toHaveBeenCalledWith("# new\n");
  expect(fake.setModelLanguage).toHaveBeenCalledWith(fake.original, "python");
  wrapper.unmount();
});
