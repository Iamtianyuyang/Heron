import { enableAutoUnmount, mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import CodeContextMenu from "../CodeContextMenu.vue";
import { codeAnchorFromSelection } from "../../lib/codeAnchors";
import { BridgeKey } from "../../lib/bridge";
import { AgentSessionKey } from "../../composables/useAgentSession";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { THEORY_REGISTRY_SAVE, type RegistrySaveRequest } from "../../lib/theoryRegistrySave";
import type { CodeAnchor, TheoryRegion } from "../../lib/types";

enableAutoUnmount(afterEach);

afterEach(() => {
  document.body.innerHTML = "";
});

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

function setup(overrides: { content?: string; selection?: import("../../lib/types").CodeSelection; regions?: TheoryRegion[] } = {}) {
  const content = overrides.content ?? text;
  const selection = overrides.selection ?? { path: "code/train.py", startLine: 1, endLine: 2, text };
  const menuFile = overrides.regions ? { ...file, regions: overrides.regions } : file;
  const workspace = { state: { project: { root: "C:/project" }, file: { path: "code/train.py", content }, codeSelection: selection, fileLoading: false, links: null, theoryPath: "theory/noise.md", theoryPaths: ["theory/noise.md"] }, setCodeSelection: vi.fn(), selectTheory: vi.fn() };
  const agent = { state: { prompt: "", running: false, settings: { agentProgram: "codex" } }, configured: { value: true }, send: vi.fn(), openSettings: vi.fn() };
  const copyText = vi.fn().mockResolvedValue(undefined);
  const loadTheoryLinks = vi.fn();
  const bridge = { copyText, loadTheoryLinks };
  const wrapper = mount(CodeContextMenu, { attachTo: document.body, props: { links: { path: "theory/links.yaml", file: menuFile, hash: "hash", exists: true, warnings: [] } }, global: { provide: { [WorkspaceKey as symbol]: workspace, [AgentSessionKey as symbol]: agent, [BridgeKey as symbol]: bridge } } });
  return { wrapper, workspace, agent, copyText, loadTheoryLinks, bridge };
}

function menuButton(label: string): HTMLButtonElement {
  const button = [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(
    item => item.querySelector(".context-menu-label")?.textContent === label,
  );
  if (!button) {
    throw new Error(`menu button not found: ${label}`);
  }
  return button;
}

it("opens a dynamic code selection menu with search, comparison and handoff", async () => {
  const { wrapper, copyText } = setup();
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  const text = document.body.textContent!;
  expect(text).toContain("复制代码");
  expect(text).toContain("复制代码与位置");
  expect(text).toContain("关联理论 / 检索候选");
  expect(text).toContain("AI 解读");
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

it("freezes the project root and registry snapshot when the menu opens", async () => {
  const { wrapper } = setup();
  const captured: RegistrySaveRequest[] = [];
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<RegistrySaveRequest>).detail;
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
  expect(captured[0].base).toMatchObject({ hash: "hash", exists: true, file: { links: [{ id: "link-1" }] } });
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
  expect(detail.base.hash).toBe("hash");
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

it("refreshes the open snapshot after a conflict so the same menu retry succeeds", async () => {
  const { wrapper, loadTheoryLinks } = setup();
  const external = { ...region, id: "region-external", label: "外部新增区域" };
  const refreshed = { path: "theory/links.yaml", hash: "hash-new", exists: true, warnings: [], file: { ...file, regions: [...file.regions, external] } };
  loadTheoryLinks.mockResolvedValue(refreshed);
  const saves: RegistrySaveRequest[] = [];
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<RegistrySaveRequest>).detail;
    saves.push(detail);
    detail.handled = true;
    detail.resolve(saves.length > 1);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "关联理论 / 检索候选")!.click();
  await nextTick();
  await wrapper.get(".manual-region-link select").setValue("region-1");
  await wrapper.get(".manual-region-link button:first-of-type").trigger("click");
  await vi.waitFor(() => expect(loadTheoryLinks).toHaveBeenCalledOnce());
  await vi.waitFor(() => expect(document.activeElement).toBe(wrapper.get(".source-theory-candidates [role=status]").element));
  expect(wrapper.get(".source-theory-candidates .source-context-notice").text()).toContain("外部改动已保留");
  expect(wrapper.text()).toContain("再次确认");
  expect(saves[0].base.hash).toBe("hash");
  await wrapper.get(".manual-region-link button:first-of-type").trigger("click");
  await vi.waitFor(() => expect(saves).toHaveLength(2));
  expect(saves[1].base).toMatchObject({ hash: "hash-new" });
  expect(saves[1].base.file.regions).toContainEqual(external);
  expect(saves[1].file.regions).toContainEqual(external);
  expect(saves[1].file.links).toHaveLength(2);
  await vi.waitFor(() => expect(wrapper.find(".source-theory-candidates").exists()).toBe(false));
  expect(wrapper.text()).toContain("关联已保存");
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("shows refreshed link values and requires confirmation after an editor conflict", async () => {
  const { wrapper, loadTheoryLinks } = setup();
  const refreshedLink = { ...file.links[0], role: "validates" as const, note: "外部修改说明" };
  const refreshed = { path: "theory/links.yaml", hash: "hash-new", exists: true, warnings: [], file: { ...file, links: [refreshedLink] } };
  loadTheoryLinks.mockResolvedValue(refreshed);
  const saves: RegistrySaveRequest[] = [];
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<RegistrySaveRequest>).detail;
    saves.push(detail);
    detail.handled = true;
    detail.resolve(saves.length > 1);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "编辑关联")!.click();
  await nextTick();
  await wrapper.get(".source-link-editor textarea").setValue("本地尚未保存的修改");
  await wrapper.get(".source-link-editor .primary-button").trigger("click");
  await vi.waitFor(() => expect(loadTheoryLinks).toHaveBeenCalledOnce());
  expect((wrapper.get(".source-link-editor textarea").element as HTMLTextAreaElement).value).toBe("外部修改说明");
  expect((wrapper.get(".source-link-editor select").element as HTMLSelectElement).value).toBe("validates");
  await vi.waitFor(() => expect(document.activeElement).toBe(wrapper.get(".source-link-editor [role=status]").element));
  expect(wrapper.get(".source-link-editor .source-context-notice").text()).toContain("外部改动已保留");
  expect(wrapper.get(".source-link-editor .source-context-notice").text()).toContain("角色和说明");
  await wrapper.get(".source-link-editor .primary-button").trigger("click");
  await vi.waitFor(() => expect(saves).toHaveLength(2));
  expect(saves[1].file.links[0]).toMatchObject({ note: "外部修改说明", role: "validates" });
  await vi.waitFor(() => expect(wrapper.find(".source-link-editor").exists()).toBe(false));
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("asks to confirm deletion again after a conflict and uses the refreshed registry view", async () => {
  const { wrapper, loadTheoryLinks } = setup();
  const updated = { ...file.links[0], note: "外部修改说明" };
  const unrelated = { ...file.links[0], id: "unrelated" };
  const refreshed = { path: "theory/links.yaml", exists: true, hash: "hash-new", warnings: [], file: { ...file, links: [updated, unrelated] } };
  loadTheoryLinks.mockResolvedValue(refreshed);
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<RegistrySaveRequest>).detail;
    detail.handled = true;
    detail.resolve(save.mock.calls.length > 1);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  try {
    wrapper.vm.open({ x: 50, y: 50 });
    await nextTick();
    document.querySelector<HTMLButtonElement>('.context-menu [data-action-id="edit"]')!.click();
    await nextTick();
    const remove = wrapper.get(".source-link-editor .danger-button");
    await remove.trigger("click");
    await remove.trigger("click");
    const notice = () => wrapper.get(".source-link-editor [role=status]");
    await vi.waitFor(() => expect(document.activeElement).toBe(notice().element));
    expect(notice().text()).toBe("外部改动已保留，已重新载入；请再次点击解除关联。");
    expect(wrapper.get("textarea").element.value).toBe(updated.note);
    expect(remove.text()).toBe("解除关联");
    await remove.trigger("click");
    expect(save).toHaveBeenCalledOnce();
    await remove.trigger("click");
    expect((save.mock.calls[1][0] as CustomEvent<RegistrySaveRequest>).detail).toMatchObject({
      base: refreshed,
      file: { links: [unrelated] },
    });
    await vi.waitFor(() => expect(wrapper.find(".source-link-editor").exists()).toBe(false));
  } finally {
    window.removeEventListener(THEORY_REGISTRY_SAVE, save);
    wrapper.unmount();
  }
});

it("focuses the reopened editor after a pending save fails", async () => {
  const { wrapper, loadTheoryLinks } = setup();
  const refreshedLink = { ...file.links[0], note: "外部修改说明" };
  loadTheoryLinks.mockResolvedValue({ path: "theory/links.yaml", hash: "hash-new", exists: true, warnings: [], file: { ...file, links: [refreshedLink] } });
  let resolveSave!: (ok: boolean) => void;
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<RegistrySaveRequest>).detail;
    detail.handled = true;
    resolveSave = detail.resolve;
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  try {
    wrapper.vm.open({ x: 50, y: 50 });
    await nextTick();
    document.querySelector<HTMLButtonElement>('.context-menu [data-action-id="edit"]')!.click();
    await nextTick();
    await wrapper.get(".source-link-editor .primary-button").trigger("click");
    await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());

    await wrapper.get(".source-link-cancel").trigger("click");
    expect(wrapper.find(".source-link-editor").exists()).toBe(false);
    wrapper.vm.open({ x: 50, y: 50 });
    await nextTick();
    document.querySelector<HTMLButtonElement>('.context-menu [data-action-id="edit"]')!.click();
    await nextTick();
    expect(wrapper.find(".source-link-editor").exists()).toBe(true);

    resolveSave(false);
    const notice = () => wrapper.get(".source-link-editor [role=status]");
    await vi.waitFor(() => expect(notice().text()).toContain("外部改动已保留"));
    await vi.waitFor(() => expect(document.activeElement).toBe(notice().element));
  } finally {
    window.removeEventListener(THEORY_REGISTRY_SAVE, save);
    wrapper.unmount();
  }
});

it("closes the editor when the external change removed its link", async () => {
  const { wrapper, loadTheoryLinks } = setup();
  loadTheoryLinks.mockResolvedValue({ path: "theory/links.yaml", hash: "hash-new", exists: true, warnings: [], file: { ...file, links: [] } });
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail;
    detail.handled = true;
    detail.resolve(false);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "编辑关联")!.click();
  await nextTick();
  await wrapper.get(".source-link-editor .primary-button").trigger("click");
  await vi.waitFor(() => expect(wrapper.text()).toContain("该关联已被外部操作删除"));
  expect(wrapper.find(".source-link-editor").exists()).toBe(false);
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("uses neutral wording for a same-hash rejection", async () => {
  const { wrapper, loadTheoryLinks } = setup();
  loadTheoryLinks.mockResolvedValue({ path: "theory/links.yaml", hash: "hash", exists: true, warnings: [], file });
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail;
    detail.handled = true;
    detail.resolve(false);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "编辑关联")!.click();
  await nextTick();
  await wrapper.get(".source-link-editor .primary-button").trigger("click");
  await vi.waitFor(() => expect(wrapper.text()).toContain("最新数据未变化"));
  expect(wrapper.text()).not.toContain("写入权限");
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("explains a missing bridge instead of claiming a permission problem", async () => {
  const { wrapper, bridge } = setup();
  (bridge as unknown as { loadTheoryLinks?: unknown }).loadTheoryLinks = undefined;
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail;
    detail.handled = true;
    detail.resolve(false);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "编辑关联")!.click();
  await nextTick();
  await wrapper.get(".source-link-editor .primary-button").trigger("click");
  await vi.waitFor(() => expect(wrapper.text()).toContain("当前环境无法读取最新关联数据"));
  expect(wrapper.text()).not.toContain("写入权限");
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("clears a manually chosen region removed by the external change", async () => {
  const { wrapper, loadTheoryLinks } = setup();
  loadTheoryLinks.mockResolvedValue({ path: "theory/links.yaml", hash: "hash-new", exists: true, warnings: [], file: { ...file, regions: [] } });
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail;
    detail.handled = true;
    detail.resolve(false);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "关联理论 / 检索候选")!.click();
  await nextTick();
  await wrapper.get(".manual-region-link select").setValue("region-1");
  await wrapper.get(".manual-region-link button:first-of-type").trigger("click");
  await vi.waitFor(() => expect(wrapper.text()).toContain("所选区域已不存在"));
  expect((wrapper.get(".manual-region-link select").element as HTMLSelectElement).value).toBe("");
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("aborts a new link when the menu snapshot changes while the anchor resolves", async () => {
  const { wrapper } = setup();
  const pendingAnchor = deferred<CodeAnchor>();
  vi.mocked(codeAnchorFromSelection).mockReturnValueOnce(pendingAnchor.promise);
  const save = vi.fn();
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  const open = (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open;
  open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "关联理论 / 检索候选")!.click();
  await nextTick();
  await wrapper.get(".theory-candidate-link").trigger("click");
  open({ x: 50, y: 50 });
  await nextTick();
  pendingAnchor.resolve({ path: "code/train.py", language: "python", symbol: null, start: 1, end: 2, snippet: text, hash: "sha256:0" });
  await vi.waitFor(() => expect(wrapper.text()).toContain("关联数据已重新载入"));
  expect(save).not.toHaveBeenCalled();
  window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  wrapper.unmount();
});

it("keeps a failed conflict refresh actionable and never overwrites", async () => {
  const { wrapper, loadTheoryLinks } = setup();
  loadTheoryLinks.mockRejectedValue(new Error("registry read failed"));
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail;
    detail.handled = true;
    detail.resolve(false);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();
  [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "关联理论 / 检索候选")!.click();
  await nextTick();
  await wrapper.get(".manual-region-link select").setValue("region-1");
  await wrapper.get(".manual-region-link button:first-of-type").trigger("click");
  await vi.waitFor(() => expect(wrapper.text()).toContain("读取最新数据失败"));
  expect(wrapper.find(".source-theory-candidates").exists()).toBe(true);
  expect(save).toHaveBeenCalledOnce();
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

it("opens the AI submenu and sends the chosen intent with the exact code context", async () => {
  const { wrapper, agent } = setup();
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();

  menuButton("AI 解读").click();
  await nextTick();
  const submenuLabels = [...document.querySelectorAll<HTMLElement>("[data-context-subaction] .context-menu-label")]
    .map(label => label.textContent);
  expect(submenuLabels).toEqual([
    "解释代码",
    "还原数学公式",
    "分析算法流程",
    "时间与空间复杂度",
    "检查理论与实现是否一致",
  ]);

  menuButton("还原数学公式").click();
  await nextTick();
  expect(agent.send).toHaveBeenCalledOnce();
  expect(agent.state.prompt).toContain("还原对应的数学公式");
  expect(agent.state.prompt).toContain("code/train.py");
  expect(agent.state.prompt).toContain("def cosine_schedule");
  expect(document.querySelector('[role="menu"]')).toBeNull();
});

it("adds a note through the existing link editor", async () => {
  const { wrapper } = setup();
  (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
  await nextTick();

  menuButton("编辑笔记").click();
  await nextTick();

  expect(wrapper.find(".source-link-editor").exists()).toBe(true);
  expect((wrapper.get(".source-link-editor textarea").element as HTMLTextAreaElement).value).toBe("原始说明");
});

it("arms deletion in the editor before removing the selected link", async () => {
  const { wrapper } = setup();
  const save = vi.fn((event: Event) => {
    const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail;
    detail.handled = true;
    detail.resolve(true);
  });
  window.addEventListener(THEORY_REGISTRY_SAVE, save);
  try {
    (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
    await nextTick();
    menuButton("解除关联").click();
    await nextTick();

    const danger = wrapper.get(".source-link-editor .danger-button");
    expect(danger.text()).toBe("确认解除关联");
    await danger.trigger("click");
    await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect((save.mock.calls[0][0] as CustomEvent).detail.file.links).toHaveLength(0);
  } finally {
    window.removeEventListener(THEORY_REGISTRY_SAVE, save);
  }
});

describe("selection columns", () => {
  const rows = Array.from({ length: 240 }, (_, index) => `row_${index + 1} = ${index + 1}`);
  rows[20] = "    def validate(self) -> None:";
  rows[21] = "        self.n_samples = 800";
  rows[22] = "        return None";
  rows[210] = "    def sample_ddpm(self):";
  rows[211] = "        for index in range(self.timesteps):";
  rows[212] = "            x0 = np.clip(x0, -8.0, 8.0)";
  rows[213] = "            math.sqrt(abar_previous) * beta / one_minus_abar * x0";
  const content = rows.join("\n");

  async function saveSelection(selection: import("../../lib/types").CodeSelection) {
    const candidate = { ...region, theory: { ...region.theory, start: { ...anchor, text: "sample_ddpm timesteps" } } };
    const { wrapper } = setup({ content, selection, regions: [candidate] });
    const save = vi.fn((event: Event) => {
      const detail = (event as CustomEvent<{ handled: boolean; resolve: (ok: boolean) => void }>).detail;
      detail.handled = true;
      detail.resolve(true);
    });
    window.addEventListener(THEORY_REGISTRY_SAVE, save);
    (wrapper.vm as unknown as { open: (position: { x: number; y: number }) => void }).open({ x: 50, y: 50 });
    await nextTick();
    [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find(button => button.textContent === "关联理论 / 检索候选")!.click();
    await nextTick();
    await wrapper.get(".theory-candidate-link").trigger("click");
    await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());
    const saved = (save.mock.calls[0][0] as CustomEvent).detail.file.links[1].code;
    window.removeEventListener(THEORY_REGISTRY_SAVE, save);
    wrapper.unmount();
    return saved;
  }

  it("stores the last full line when a selection ends at the next line's column 1 (#17)", async () => {
    const saved = await saveSelection({
      path: "code/train.py",
      startLine: 21, startColumn: 1, endLine: 24, endColumn: 1,
      text: [rows[20], rows[21], rows[22], ""].join("\n"),
    });
    expect(saved).toMatchObject({ start: 21, end: 23, startColumn: 1, endColumn: 1 });
    expect(saved.snippet.split("\n")).toHaveLength(3);
  });

  it("keeps the end line of a selection that stops mid-line (#23)", async () => {
    const saved = await saveSelection({
      path: "code/train.py",
      startLine: 211, startColumn: 1, endLine: 214, endColumn: 20,
      text: [...rows.slice(210, 213), rows[213].slice(0, 19)].join("\n"),
    });
    expect(saved).toMatchObject({ start: 211, end: 214, startColumn: 1, endColumn: 20 });
    expect(saved.snippet.split("\n")).toHaveLength(4);
  });
});
