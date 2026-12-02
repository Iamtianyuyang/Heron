import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { expect, it, vi } from "vitest";
import CodeContextMenu from "../CodeContextMenu.vue";
import { codeAnchorFromSelection } from "../../lib/codeAnchors";
import { BridgeKey } from "../../lib/bridge";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { THEORY_REGISTRY_SAVE } from "../../lib/theoryRegistrySave";
import type { CodeAnchor, TheoryRegion } from "../../lib/types";

vi.mock("../../lib/codeAnchors", async importOriginal => {
  const actual = await importOriginal<typeof import("../../lib/codeAnchors")>();
  return { ...actual, codeAnchorFromSelection: vi.fn(actual.codeAnchorFromSelection) };
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

const text = "def cosine_schedule(step):\n    return alpha_bar";
const anchor = { text: "cosine alpha_bar noise schedule", prefix: "", suffix: "", ordinal: 1, hash: "" };
const region: TheoryRegion = { id: "region-1", parentId: null, theory: { path: "theory/noise.md", heading: [], start: { ...anchor }, end: { ...anchor } }, kind: "definition", label: "噪声调度", summary: "", source: "user", review: "confirmed", muted: false, color: 0, createdAt: "", updatedAt: "" };
const file: import("../../lib/types").TheoryLinksFile = { schema: 1 as const, regions: [region], links: [{ id: "link-1", regionId: "other-region", theory: { path: region.theory.path, heading: [], quote: { ...anchor } }, code: { path: "code/train.py", language: "python", symbol: null, start: 1, end: 2, snippet: text, hash: "" }, role: "implements", note: "原始说明", source: "user", review: "confirmed", muted: false, createdAt: "", updatedAt: "" }] };

function setup() {
  const workspace = { state: { project: { root: "C:/project" }, file: { path: "code/train.py", content: text }, codeSelection: { path: "code/train.py", startLine: 1, endLine: 2, text }, fileLoading: false, links: null, theoryPath: "theory/noise.md", theoryPaths: ["theory/noise.md"] }, setCodeSelection: vi.fn(), selectTheory: vi.fn() };
  const agent = { state: { prompt: "", running: false, settings: { agentProgram: "codex" } }, configured: { value: true }, send: vi.fn(), openSettings: vi.fn() };
  const copyText = vi.fn().mockResolvedValue(undefined);
  const wrapper = mount(CodeContextMenu, { props: { links: { path: "theory/links.yaml", file, hash: "hash", exists: true } }, global: { provide: { [WorkspaceKey as symbol]: workspace, [AgentSessionKey as symbol]: agent, [BridgeKey as symbol]: { copyText } } } });
  return { wrapper, workspace, agent, copyText };
}

it("opens a dynamic code selection menu with search, comparison and handoff", async () => {
  const { wrapper, copyText } = setup();
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  const text = document.body.textContent!;
  expect(text).toContain("复制代码");
  expect(text).toContain("复制代码与位置");
  expect(text).toContain("关联理论 / 检索候选");
  expect(text).toContain("AI 解读与理论对照");
  expect(text).toContain("发送至 Agent");
  const copy = [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "复制代码与位置")!;
  copy.click();
  await nextTick();
  expect(copyText).toHaveBeenCalledWith(expect.stringContaining("code/train.py:L1-L2"));
  expect(copyText).toHaveBeenCalledWith(expect.stringContaining("def cosine_schedule"));
  wrapper.unmount();
});

it("edits the existing role and note without writing on cancel", async () => {
  const { wrapper } = setup();
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "编辑关联")!.click();
  await nextTick();
  expect(wrapper.get("textarea").element.value).toBe("原始说明");
  const saves = vi.fn();
  window.addEventListener(THEORY_REGISTRY_SAVE, saves);
  await wrapper.get(".source-link-cancel").trigger("click");
  expect(saves).not.toHaveBeenCalled();
  window.removeEventListener(THEORY_REGISTRY_SAVE, saves);
  wrapper.unmount();
});

it("keeps the code selection when starting a new theory selection", async () => {
  const { wrapper, workspace } = setup();
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "关联理论 / 检索候选")!.click();
  await nextTick();
  await wrapper.get(".manual-region-link button:last-child").trigger("click");
  expect(workspace.selectTheory).toHaveBeenCalledWith("theory/noise.md");
  expect(workspace.state.codeSelection.text).toBe(text);
  expect(wrapper.text()).toContain("已保留代码选区");
  wrapper.unmount();
});

it("freezes the project root and registry hash when the menu opens", async () => {
  const { wrapper } = setup();
  const captured: Array<{ baseHash: string | null; projectRoot: string }> = [];
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<{ baseHash: string | null; projectRoot: string; handled: boolean; resolve: (ok: boolean) => void }>).detail;
    captured.push(detail);
    detail.handled = true;
    detail.resolve(true);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "编辑关联")!.click();
  await nextTick();
  await wrapper.get(".primary-button").trigger("click");
  await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());
  expect(captured[0].projectRoot).toBe("C:/project");
  expect(captured[0].baseHash).toBe("hash");
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("edits the snapshot link after switching files using its project and hash", async () => {
  const { wrapper, workspace } = setup();
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail;
    detail.handled = true;
    detail.resolve(true);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  workspace.state.file = { path: "code/other.py", content: text };
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "编辑关联")!.click();
  await nextTick();
  await wrapper.get("textarea").setValue("updated");
  await wrapper.get(".primary-button").trigger("click");
  expect(save).toHaveBeenCalledOnce();
  const detail = (save.mock.calls[0][0] as CustomEvent).detail;
  expect(detail.projectRoot).toBe("C:/project");
  expect(detail.baseHash).toBe("hash");
  expect(detail.file.links[0]).toMatchObject({ id: "link-1", note: "updated", code: { path: "code/train.py" } });
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("refuses to save an open menu after the project switched", async () => {
  const { wrapper, workspace } = setup();
  const save = vi.fn();
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "编辑关联")!.click();
  await nextTick();
  workspace.state.project = { root: "C:/other" };
  await wrapper.get(".primary-button").trigger("click");
  await nextTick();
  expect(save).not.toHaveBeenCalled();
  expect(wrapper.text()).toContain("项目已切换，关联未保存");
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it.each(["project", "file"] as const)("drops a new link when the %s changes while its anchor is computed", async kind => {
  const { wrapper, workspace } = setup();
  const pendingAnchor = deferred<CodeAnchor>();
  vi.mocked(codeAnchorFromSelection).mockReturnValueOnce(pendingAnchor.promise);
  const save = vi.fn();
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "关联理论 / 检索候选")!.click();
  await nextTick();
  await wrapper.get(".theory-candidate-link").trigger("click");
  if (kind === "project") {
    workspace.state.project = { root: "C:/other" };
  } else {
    workspace.state.file = { path: "code/other.py", content: text };
  }
  pendingAnchor.resolve({ path: "code/train.py", language: "python", symbol: null, start: 1, end: 2, snippet: text, hash: "sha256:0" });
  await vi.waitFor(() => expect(wrapper.text()).toContain("已切换，关联未保存"));
  expect(save).not.toHaveBeenCalled();
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("searches saved real regions with visible evidence and can create a link", async () => {
  const { wrapper } = setup();
  const save = vi.fn((event: Event) => { const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail; expect(detail).toBeDefined(); detail.handled = true; detail.resolve(true); });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "关联理论 / 检索候选")!.click();
  await nextTick();
  expect(wrapper.text()).toContain("噪声调度");
  expect(wrapper.text()).toContain("匹配标识符");
  expect(wrapper.text()).toContain("cosine alpha_bar noise schedule");
  await wrapper.get(".theory-candidate-link").trigger("click");
  await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());
  expect((save.mock.calls[0][0] as CustomEvent).detail.file.links).toHaveLength(2);
  expect((save.mock.calls[0][0] as CustomEvent).detail.file.links[1].code.hash).toMatch(/^sha256:[0-9a-f]{64}$/);
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});
