import { afterEach, expect, it, vi } from "vitest";
import { effectScope, reactive } from "vue";
import { createNavigation } from "../useNavigation";
import type { WorkspaceApi } from "../useWorkspace";

const openDesk = () => {
  const state = reactive({
    project: { root: "paper" },
    selectedPath: null as string | null,
    fileError: null as string | null,
  });
  const selectCode = vi.fn((path: string) => { state.selectedPath = path; state.fileError = null; });
  const selectTheory = vi.fn();
  const scope = effectScope();
  scopes.push(scope);
  const nav = scope.run(() => createNavigation({ state, selectCode, selectTheory } as unknown as WorkspaceApi))!;
  return { nav, state, selectCode };
};

const scopes: ReturnType<typeof effectScope>[] = [];
afterEach(() => { for (const scope of scopes.splice(0)) scope.stop(); });

it("holds only the latest destination and selects a file once per request", () => {
  const { nav, selectCode } = openDesk();
  nav.openCode("a.py", 205);
  nav.openCode("b.py", 194);
  expect(nav.codeJump.value).toEqual({path:"b.py", line:194});
  nav.consumeCodeJump();
  expect(nav.codeJump.value).toBeNull();
  expect(selectCode.mock.calls).toEqual([["a.py"], ["b.py"]]);
});

it("never replays delayed navigation across projects, tabs, failed reads or changes of view", () => {
  const { nav, state } = openDesk();
  for (const abandon of [
    () => { state.project = { root: "other" }; },
    () => { state.selectedPath = "b.py"; },
    () => { state.fileError = "missing"; },
    () => { nav.openTheory("papers/p.pdf"); },
    () => { nav.navigate("docs"); },
    () => { nav.openCode("a.py"); },
  ]) {
    nav.openCode("a.py", 31);
    expect(nav.codeJump.value?.line).toBe(31);
    abandon();
    expect(nav.codeJump.value).toBeNull();
  }
});

it("discards a mismatched selection and rejects invalid line numbers", () => {
  const { nav } = openDesk();
  nav.openCode("a.py", 9, {path:"b.py",startLine:9,endLine:9,text:"x"});
  expect(nav.codeJump.value).toEqual({path:"a.py",line:9});
  for (const line of [0,-1,1.2,NaN,Infinity]) {
    nav.openCode("a.py", line);
    expect(nav.codeJump.value).toBeNull();
  }
});
