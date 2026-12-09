import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { h, nextTick } from "vue";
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

interface WorkspaceFixture {
  regions?: Array<Record<string, unknown>>;
  links?: Array<Record<string, unknown>>;
}

function mountWorkspace(fixture: WorkspaceFixture = {}) {
  const workspace = {
    state: {
      project: { root: "fixture" },
      theoryPath,
      selectedPath: "code/ddpm.py",
      file: { path: "code/ddpm.py", content: "first\nsecond" },
      selectCode: vi.fn(),
    },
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
        },
      },
    },
  });
  return { wrapper, workspace };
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
  expect(paths[0].attributes("d")).toContain("M 480 110 ");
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
  expect(wrapper.findAll(".unified-connectors path")[0].attributes("d")).toContain("M 480 210 ");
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
  expect(d.every((value) => value.includes("M 480 110 "))).toBe(true);
  expect(d.some((value) => value.includes("530 130"))).toBe(true);
  expect(d.some((value) => value.includes("530 150"))).toBe(true);
  expect(JSON.parse(mark.dataset.regionIds ?? "[]")).toEqual(["reg_a", "reg_b"]);

  mark.dispatchEvent(new Event("pointerover", { bubbles: true }));
  await nextTick();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(2);

  mark.dataset.regionId = "reg_b";
  mark.classList.remove("tone-1");
  mark.classList.add("tone-3");
  mark.dispatchEvent(new Event("scroll"));
  await settle();
  expect(wrapper.findAll(".unified-connectors path")).toHaveLength(2);
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(2);

  theory.dispatchEvent(new Event("pointerleave"));
  await nextTick();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(0);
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
  await wrapper.get('button[aria-label="关闭分栏使用提示"]').trigger("click");
  expect(wrapper.find(".unified-hint").exists()).toBe(false);

  wrapper.unmount();
  const second = mountWorkspace().wrapper;
  await settle();
  expect(second.find(".unified-hint").exists()).toBe(false);
});
