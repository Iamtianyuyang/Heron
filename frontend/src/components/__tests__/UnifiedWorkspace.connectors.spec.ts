import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { h, nextTick, reactive } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import UnifiedWorkspace from "../UnifiedWorkspace.vue";
import SourcePanel from "../../panels/SourcePanel.vue";
import { useWorkMode, WorkModeKey } from "../../composables/useWorkMode";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";

const source = vi.hoisted(() => ({
  lineTop: 100,
  calls: [] as number[],
}));

vi.mock("../../panels/SourcePanel.vue", () => ({
  default: {
    name: "SourcePanelStub",
    props: ["embedded", "revealTarget"],
    emits: ["scroll"],
    setup(_props: unknown, { expose }: { expose: (value: object) => void }) {
      expose({
        getLineAnchor(line: number) {
          source.calls.push(line);
          return {
            top: source.lineTop + line * 20,
            left: 6,
            height: 20,
            visible: true,
            side: null,
            viewportTop: 0,
            viewportBottom: 800,
          };
        },
      });
      return () => h("div", { class: "source-stub" });
    },
  },
}));
vi.mock("../../panels/TheoryPanel.vue", () => ({
  default: { render: () => null },
}));
enableAutoUnmount(afterEach);
afterEach(() => localStorage.clear());

const theoryPath = "theory/ddpm.md";

const followRegions = [
  { id: "reg_a", theory: { path: theoryPath }, label: "alpha" },
  { id: "reg_b", theory: { path: theoryPath }, label: "beta" },
];
const followLinks = [
  {
    id: "lnk_a",
    regionId: "reg_a",
    muted: false,
    code: { path: "code/a.py", start: 1, end: 1, snippet: "alpha" },
  },
  {
    id: "lnk_b",
    regionId: "reg_b",
    muted: false,
    code: { path: "code/b.py", start: 1, end: 1, snippet: "beta" },
  },
];

interface WorkspaceFixture {
  regions?: Array<Record<string, unknown>>;
  links?: Array<Record<string, unknown>>;
  files?: Record<string, string>;
  readProjectFile?: (path: string) => Promise<{ path: string; content: string }>;
}

function mountWorkspace(fixture: WorkspaceFixture = {}) {
  const selectCode = vi.fn();
  const workspace = {
    selectCode,
    state: reactive({
      project: { root: "fixture" },
      theoryPath,
      selectedPath: "code/ddpm.py",
      file: { path: "code/ddpm.py", content: "first\nsecond" },
      selectCode,
    }),
  };
  const regions = fixture.regions ?? [
    { id: "reg_a", theory: { path: theoryPath }, label: "前向过程" },
  ];
  const links = fixture.links ?? [
    {
      id: "lnk_a",
      regionId: "reg_a",
      muted: false,
      code: { path: "code/ddpm.py", start: 1, end: 1, snippet: "first" },
    },
    {
      id: "lnk_b",
      regionId: "reg_a",
      muted: false,
      code: { path: "code/ddpm.py", start: 2, end: 2, snippet: "second" },
    },
  ];
  const wrapper = mount(UnifiedWorkspace, {
    attachTo: document.body,
    global: {
      provide: {
        [WorkModeKey]: useWorkMode(),
        [WorkspaceKey]: workspace,
        [BridgeKey]: {
          mode: "ready",
          loadTheoryLinks: async () => ({ file: { regions, links } }),
          readProjectFile: fixture.readProjectFile ?? (async (path: string) => ({
            path,
            content: fixture.files?.[path] ?? "first\nsecond",
          })),
        },
      },
    },
  });
  return { wrapper, workspace };
}

function mountFollowWorkspace(links = followLinks) {
  return mountWorkspace({
    regions: followRegions,
    links,
    files: { "code/a.py": "alpha\nrest", "code/b.py": "beta\nrest" },
  });
}

function rects(wrapper: ReturnType<typeof mountWorkspace>["wrapper"]) {
  const panes = wrapper.get(".unified-panes").element;
  vi.spyOn(panes, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 1000, 800));
  const theory = wrapper.get("#unified-theory-pane").element;
  vi.spyOn(theory, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 500, 800));
  const code = wrapper.get("#unified-code-pane").element;
  vi.spyOn(code, "getBoundingClientRect").mockReturnValue(new DOMRect(524, 0, 476, 800));
  return { theory };
}

function addRegion(theory: Element, top: number) {
  const mark = document.createElement("span");
  mark.className = "theory-region-mark";
  mark.dataset.regionId = "reg_a";
  vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(
    new DOMRect(300, top, 150, 20),
  );
  theory.append(mark);
  return mark;
}

function addSharedFormula(
  theory: Element,
  owners: string[],
  tones: Record<string, number>,
  top: number,
) {
  const mark = document.createElement("span");
  mark.className = `theory-region-mark theory-formula-mark tone-${tones[owners[0]]}`;
  mark.dataset.regionIds = JSON.stringify(owners);
  mark.dataset.regionTones = JSON.stringify(tones);
  mark.dataset.regionId = owners[0];
  vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(
    new DOMRect(300, top, 150, 20),
  );
  theory.append(mark);
  return mark;
}

async function settle() {
  await nextTick();
  await new Promise<void>((resolve) =>
    requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
  );
  await flushPromises();
}

it("draws one line per code link and tracks theory and code scroll", async () => {
  source.lineTop = 100;
  source.calls = [];
  const { wrapper } = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  const mark = addRegion(theory, 100);
  mark.dispatchEvent(new Event("scroll", { bubbles: false }));
  await settle();

  const paths = wrapper.findAll(".unified-connectors path");
  expect(paths).toHaveLength(2);
  // The region frame wraps the mark (right edge 450) plus its 12px padding,
  // and the connector leaves from that frame edge instead of the old gutter.
  // Both lines leave from the same port at the center of the visible frame.
  for (const line of paths) expect(line.attributes("d")).toMatch(/^M 462 106 /);
  expect(paths[0].attributes("d")).toContain("530 130");
  expect(paths[1].attributes("d")).toContain("530 150");
  expect(source.calls).toEqual(expect.arrayContaining([1, 2]));

  source.lineTop = 140;
  wrapper.getComponent(SourcePanel).vm.$emit("scroll");
  await settle();
  expect(wrapper.findAll(".unified-connectors path")[0].attributes("d")).toContain("530 170");

  vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(new DOMRect(300, 200, 150, 20));
  mark.dispatchEvent(new Event("scroll", { bubbles: false }));
  await settle();
  const shifted = wrapper.findAll(".unified-connectors path");
  expect(shifted).toHaveLength(2);
  for (const line of shifted) expect(line.attributes("d")).toMatch(/^M 462 206 /);
});

it("maps a shared formula to every real owner link without fabricating a third", async () => {
  source.lineTop = 100;
  source.calls = [];
  const { wrapper } = mountWorkspace({
    regions: [
      { id: "reg_a", theory: { path: theoryPath }, label: "alpha" },
      { id: "reg_b", theory: { path: theoryPath }, label: "beta" },
    ],
    links: [
      {
        id: "lnk_a",
        regionId: "reg_a",
        muted: false,
        code: { path: "code/ddpm.py", start: 1, end: 1, snippet: "first" },
      },
      {
        id: "lnk_b",
        regionId: "reg_b",
        muted: false,
        code: { path: "code/ddpm.py", start: 2, end: 2, snippet: "second" },
      },
    ],
  });
  await flushPromises();
  const { theory } = rects(wrapper);
  const mark = addSharedFormula(theory, ["reg_a", "reg_b"], { reg_a: 1, reg_b: 3 }, 100);
  mark.dispatchEvent(new Event("scroll"));
  await settle();

  const paths = wrapper.findAll(".unified-connectors path");
  expect(paths).toHaveLength(2);
  const d = paths.map((path) => path.attributes("d") ?? "");
  expect(d.every((value) => value.startsWith("M 462 "))).toBe(true);
  expect(d.some((value) => value.includes("530 130"))).toBe(true);
  expect(d.some((value) => value.includes("530 150"))).toBe(true);
  expect(JSON.parse(mark.dataset.regionIds ?? "[]")).toEqual(["reg_a", "reg_b"]);

  mark.dispatchEvent(new Event("pointerover", { bubbles: true }));
  await nextTick();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(2);
  theory.dispatchEvent(new Event("pointerleave"));
  await nextTick();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(0);

  mark.dataset.regionId = "reg_b";
  mark.classList.remove("tone-1");
  mark.classList.add("tone-3");
  mark.dispatchEvent(new Event("scroll"));
  await settle();
  expect(wrapper.findAll(".unified-connectors path")).toHaveLength(2);

  mark.dispatchEvent(new Event("pointerover", { bubbles: true }));
  await nextTick();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(2);

  theory.dispatchEvent(new Event("pointerleave"));
  await nextTick();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(0);
});

it("updates hover as formula owners return and clears it when the mark detaches", async () => {
  const { wrapper } = mountWorkspace({
    regions: followRegions,
    links: [
      { id: "lnk_a", regionId: "reg_a", muted: false, code: { path: "code/ddpm.py", start: 1, end: 1, snippet: "first" } },
      { id: "lnk_b", regionId: "reg_b", muted: false, code: { path: "code/ddpm.py", start: 2, end: 2, snippet: "second" } },
    ],
  });
  await flushPromises();
  const { theory } = rects(wrapper);
  const mark = addSharedFormula(theory, ["reg_a"], { reg_a: 1 }, 100);
  mark.dispatchEvent(new Event("scroll"));
  await settle();
  expect(wrapper.findAll(".unified-connectors path")).toHaveLength(1);
  mark.dispatchEvent(new Event("pointerover", { bubbles: true }));
  await settle();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(1);

  mark.dataset.regionIds = JSON.stringify(["reg_a", "reg_b"]);
  mark.dataset.regionTones = JSON.stringify({ reg_a: 1, reg_b: 2 });
  await settle();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(2);

  const repainted = mark.cloneNode(true) as HTMLElement;
  vi.spyOn(repainted, "getBoundingClientRect").mockReturnValue(new DOMRect(300, 100, 150, 20));
  mark.replaceWith(repainted);
  await settle();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(0);
  repainted.dispatchEvent(new Event("pointerover", { bubbles: true }));
  await settle();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(2);
});

it("waits for restored PDF geometry before choosing the first visible implementation", async () => {
  const { wrapper } = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  const reader = document.createElement("div");
  reader.className = "theory-scroll pdf-reader";
  reader.dataset.textReady = "false";
  theory.append(reader);
  addRegion(reader, 90);
  await settle();
  await settle();
  expect(wrapper.getComponent(SourcePanel).props("revealTarget")).toBeFalsy();
  reader.dataset.textReady = "true";
  await settle();
  await settle();
  expect(wrapper.getComponent(SourcePanel).props("revealTarget")).toMatchObject({ path: "code/ddpm.py", start: 1 });
});

it("aligns the first visible link at the top even when scrolling has nowhere to go", async () => {
  const { wrapper } = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  const reader = document.createElement("div");
  reader.className = "theory-scroll";
  theory.append(reader);
  addRegion(reader, 90);
  await settle();
  await settle();
  expect(wrapper.getComponent(SourcePanel).props("revealTarget")).toMatchObject({ path: "code/ddpm.py", start: 1 });
});

it("offers every target for one mark, searches paths and jumps to a moved implementation", async () => {
  const { wrapper, workspace } = mountWorkspace({
    regions: followRegions,
    links: [followLinks[0], { ...followLinks[1], regionId: "reg_a", code: { ...followLinks[1].code, path: "lib/other/b.py" } }],
    files: { "lib/other/b.py": "# moved\nbeta" },
  });
  await flushPromises();
  const { theory } = rects(wrapper);
  const mark = addRegion(theory, 90);
  mark.click();
  await nextTick();
  expect(wrapper.findAll(".pair-choice")).toHaveLength(2);
  expect(workspace.selectCode).not.toHaveBeenCalled();
  const search = wrapper.get('.pair-picker input');
  await search.setValue("alpha other/b");
  expect(wrapper.findAll(".pair-choice")).toHaveLength(1);
  await search.trigger("keydown", { key: "Enter" });
  await flushPromises();
  expect(workspace.selectCode).toHaveBeenCalledWith("lib/other/b.py");
  expect(wrapper.getComponent(SourcePanel).props("revealTarget")).toMatchObject({ path: "lib/other/b.py", start: 2 });
});

it("honors a direct click while the reader finishes scrolling to the mark", async () => {
  let finish!: (value: { path: string; content: string }) => void;
  const held = new Promise<{ path: string; content: string }>(resolve => { finish = resolve; });
  const { wrapper, workspace } = mountWorkspace({
    regions: followRegions, links: followLinks,
    readProjectFile: path => path === "code/b.py" ? held : Promise.resolve({ path, content: "alpha" }),
  });
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 180);
  const chosen = addRegion(theory, 350);
  chosen.dataset.regionId = "reg_b";
  chosen.click();
  theory.dispatchEvent(new Event("scroll"));
  await settle();
  finish({ path: "code/b.py", content: "beta" });
  await settle();
  expect(workspace.selectCode.mock.calls).toEqual([["code/b.py"]]);
});

it("keeps an explicit jump while another region passes through the reading band", async () => {
  const { wrapper, workspace } = mountFollowWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 200);
  const destination = addRegion(theory, 740);
  destination.dataset.regionId = "reg_b";
  await wrapper.get(".pair-browse").trigger("click");
  await wrapper.findAll(".pair-choice")[1].trigger("click");
  await settle();
  theory.dispatchEvent(new Event("scroll"));
  await settle();
  expect(workspace.selectCode.mock.calls).toEqual([["code/b.py"]]);
  theory.dispatchEvent(new WheelEvent("wheel", { deltaY: -120 }));
  theory.dispatchEvent(new Event("scroll"));
  await settle();
  expect(workspace.selectCode).toHaveBeenLastCalledWith("code/a.py");
});

it("follows the visible owner of a shared formula first", async () => {
  const { wrapper, workspace } = mountFollowWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  addSharedFormula(theory, ["reg_a", "reg_b"], { reg_a: 1, reg_b: 2 }, 200);

  theory.dispatchEvent(new Event("scroll"));
  await settle();

  expect(workspace.selectCode).toHaveBeenLastCalledWith("code/a.py");
});

it("follows the newly visible owner after the shared formula switches", async () => {
  const { wrapper, workspace } = mountFollowWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  const mark = addSharedFormula(theory, ["reg_a", "reg_b"], { reg_a: 1, reg_b: 2 }, 200);

  theory.dispatchEvent(new Event("scroll"));
  await settle();
  expect(workspace.selectCode).toHaveBeenLastCalledWith("code/a.py");

  workspace.selectCode.mockClear();
  mark.dataset.regionId = "reg_b";
  mark.classList.remove("tone-1");
  mark.classList.add("tone-2");
  mark.dispatchEvent(new Event("scroll"));
  await settle();

  workspace.state.selectedPath = "code/reset.py";
  await nextTick();
  workspace.selectCode.mockClear();
  theory.dispatchEvent(new Event("scroll"));
  await settle();

  expect(workspace.selectCode).toHaveBeenLastCalledWith("code/b.py");
});

it("discards a pending follow when the visible formula owner changes without scrolling", async () => {
  let finishRead!: (file: { path: string; content: string }) => void;
  const firstRead = new Promise<{ path: string; content: string }>((resolve) => {
    finishRead = resolve;
  });
  const readProjectFile = vi.fn((path: string) =>
    path === "code/a.py" ? firstRead : Promise.resolve({ path, content: "beta\nrest" }),
  );
  const { wrapper, workspace } = mountWorkspace({
    regions: followRegions,
    links: followLinks,
    readProjectFile,
  });
  await flushPromises();
  const { theory } = rects(wrapper);
  const mark = addSharedFormula(theory, ["reg_a", "reg_b"], { reg_a: 1, reg_b: 2 }, 200);

  theory.dispatchEvent(new Event("scroll"));
  await settle();
  expect(readProjectFile).toHaveBeenCalledWith("code/a.py");
  expect(workspace.selectCode).not.toHaveBeenCalled();

  mark.dataset.regionId = "reg_b";
  finishRead({ path: "code/a.py", content: "alpha\nrest" });
  await settle();
  expect(workspace.selectCode).not.toHaveBeenCalledWith("code/a.py");

  theory.dispatchEvent(new Event("scroll"));
  await settle();
  expect(workspace.selectCode).toHaveBeenLastCalledWith("code/b.py");
});

it("follows the other owner when the visible owner's link is muted", async () => {
  const links = followLinks.map((link) =>
    link.regionId === "reg_a" ? { ...link, muted: true } : link,
  );
  const { wrapper, workspace } = mountFollowWorkspace(links);
  await flushPromises();
  const { theory } = rects(wrapper);
  addSharedFormula(theory, ["reg_a", "reg_b"], { reg_a: 1, reg_b: 2 }, 200);

  theory.dispatchEvent(new Event("scroll"));
  await settle();

  expect(workspace.selectCode).toHaveBeenLastCalledWith("code/b.py");
  expect(workspace.selectCode).not.toHaveBeenCalledWith("code/a.py");
});

it("follows the second owner when only that owner is linked", async () => {
  const links = followLinks.filter((link) => link.regionId === "reg_b");
  const { wrapper, workspace } = mountFollowWorkspace(links);
  await flushPromises();
  const { theory } = rects(wrapper);
  addSharedFormula(theory, ["reg_a", "reg_b"], { reg_a: 1, reg_b: 2 }, 200);

  theory.dispatchEvent(new Event("scroll"));
  await settle();

  expect(workspace.selectCode).toHaveBeenLastCalledWith("code/b.py");
  expect(workspace.selectCode).not.toHaveBeenCalledWith("code/a.py");
});

it("hides the line and offers a located edge hint when the region is offscreen", async () => {
  const { wrapper } = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  const mark = addRegion(theory, -120);
  mark.dispatchEvent(new Event("scroll", { bubbles: false }));
  await settle();

  expect(wrapper.findAll(".unified-connectors path")).toHaveLength(0);
  const hint = wrapper.get('button[aria-label*="视口上方"][aria-label*="原理区域"]');
  const focused = vi.fn();
  window.addEventListener("heron-focus-region", focused);
  await hint.trigger("click");
  window.removeEventListener("heron-focus-region", focused);
  expect(focused).toHaveBeenCalledOnce();
  expect((focused.mock.calls[0][0] as CustomEvent).detail).toEqual({
    path: theoryPath,
    regionId: "reg_a",
  });
});

it("marks a mixed-tone edge aggregate neutrally and lists every target", async () => {
  const { wrapper } = mountWorkspace({
    regions: [
      { id: "reg_a", theory: { path: theoryPath }, label: "前向过程", color: 0 },
      { id: "reg_b", theory: { path: theoryPath }, label: "反向过程", color: 1 },
    ],
    links: [
      {
        id: "lnk_a",
        regionId: "reg_a",
        muted: false,
        code: { path: "code/ddpm.py", start: 1, end: 1, snippet: "first" },
      },
      {
        id: "lnk_b",
        regionId: "reg_b",
        muted: false,
        code: { path: "code/ddpm.py", start: 2, end: 2, snippet: "second" },
      },
    ],
  });
  await flushPromises();
  const { theory } = rects(wrapper);
  for (const [id, top] of [["reg_a", -120], ["reg_b", -80]] as const) {
    const mark = document.createElement("span");
    mark.className = "theory-region-mark";
    mark.dataset.regionId = id;
    vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(new DOMRect(300, top, 150, 20));
    theory.append(mark);
  }
  theory.dispatchEvent(new Event("scroll", { bubbles: false }));
  await settle();

  const hint = wrapper.get('button[aria-label*="视口上方"][aria-label*="原理区域"]');
  expect(hint.find(".unified-edge-dot").classes()).toContain("is-mixed");
  expect(hint.get(".unified-edge-count").text()).toBe("2");

  await hint.trigger("click");
  const picker = document.body.querySelector(".unified-hint-picker");
  expect(picker).not.toBeNull();
  const targets = [...picker!.querySelectorAll<HTMLButtonElement>(".unified-hint-target")];
  expect(targets).toHaveLength(2);
  expect(targets[0].textContent).toContain("前向过程");
  expect(targets[1].textContent).toContain("反向过程");

  const focused = vi.fn();
  window.addEventListener("heron-focus-region", focused);
  targets[1].click();
  window.removeEventListener("heron-focus-region", focused);
  expect((focused.mock.calls[0][0] as CustomEvent).detail).toEqual({
    path: theoryPath,
    regionId: "reg_b",
  });
  await nextTick();
  expect(document.body.querySelector(".unified-hint-picker")).toBeNull();
});

it("clears connector lines while a pane is collapsed", async () => {
  const { wrapper } = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 100).dispatchEvent(new Event("scroll", { bubbles: false }));
  await settle();
  expect(wrapper.findAll(".unified-connectors path")).toHaveLength(2);

  await wrapper.get('[role="separator"]').trigger("keydown", { key: "End" });
  await settle();
  expect(wrapper.find(".unified-connectors").exists()).toBe(false);
  await wrapper.get('button[aria-label="展开代码窗格"]').trigger("click");
  await settle();
  expect(wrapper.findAll(".unified-connectors path")).toHaveLength(2);
});

it("shows the split hint once and remembers its dismissal", async () => {
  const { wrapper } = mountWorkspace();
  await settle();
  expect(wrapper.get(".unified-hint").text()).toContain("拖动中间分隔条");
  expect(wrapper.get(".unified-hint").text()).toMatch(/方柄.*圆点.*配对变量.*笔记/);
  await wrapper.get('button[aria-label="关闭分栏使用提示"]').trigger("click");
  expect(wrapper.find(".unified-hint").exists()).toBe(false);

  wrapper.unmount();
  const second = mountWorkspace().wrapper;
  await settle();
  expect(second.find(".unified-hint").exists()).toBe(false);
});
