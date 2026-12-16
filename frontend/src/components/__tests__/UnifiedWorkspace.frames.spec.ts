import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { h, nextTick, reactive } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import UnifiedWorkspace from "../UnifiedWorkspace.vue";
import { useWorkMode, WorkModeKey } from "../../composables/useWorkMode";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";

const theoryPath = "theory/ddpm.md";
const root = "fixture";

vi.mock("../../panels/SourcePanel.vue", () => ({
  default: {
    name: "SourcePanelStub",
    props: ["embedded", "revealTarget"],
    emits: ["scroll"],
    setup(_props: unknown, { expose }: { expose: (value: object) => void }) {
      const line = (value: number) => ({
        top: 100 + value * 20,
        left: 6,
        height: 20,
        visible: true,
        side: null,
        viewportTop: 0,
        viewportBottom: 800,
      });
      expose({
        getLineAnchor: line,
        getRangeAnchor(start: number, end: number) {
          return {
            start: line(start),
            end: line(end),
            contentLeft: 584,
            editor: {
              left: 524,
              top: 0,
              right: 1000,
              bottom: 800,
              width: 476,
              height: 800,
            },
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

interface WorkspaceFixture {
  regions?: Array<Record<string, unknown>>;
  links?: Array<Record<string, unknown>>;
  content?: string;
}

const liveRegion = { id: "reg_a", theory: { path: theoryPath }, label: "前向过程" };
const liveLink = {
  id: "lnk_a",
  regionId: "reg_a",
  muted: false,
  code: { path: "code/ddpm.py", start: 1, end: 1, snippet: "first" },
};

function mountWorkspace(fixture: WorkspaceFixture = {}) {
  const workspace = {
    state: reactive({
      project: { root },
      theoryPath,
      selectedPath: "code/ddpm.py",
      file: { path: "code/ddpm.py", content: fixture.content ?? "first\nsecond" },
      setActiveLine: vi.fn(),
    }),
  };
  return mount(UnifiedWorkspace, {
    attachTo: document.body,
    global: {
      provide: {
        [WorkModeKey]: useWorkMode(),
        [WorkspaceKey]: workspace,
        [BridgeKey]: {
          mode: "ready",
          loadTheoryLinks: async () => ({
            file: {
              regions: fixture.regions ?? [liveRegion],
              links: fixture.links ?? [liveLink],
            },
          }),
        },
      },
    },
  });
}

function rects(wrapper: ReturnType<typeof mountWorkspace>) {
  const panes = wrapper.get(".unified-panes").element;
  vi.spyOn(panes, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 1000, 800));
  const theory = wrapper.get("#unified-theory-pane").element;
  vi.spyOn(theory, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 500, 800));
  const code = wrapper.get("#unified-code-pane").element;
  vi.spyOn(code, "getBoundingClientRect").mockReturnValue(new DOMRect(524, 0, 476, 800));
  return { theory, code };
}

function addRegion(theory: Element, top: number, regionId = "reg_a") {
  const mark = document.createElement("span");
  mark.className = "theory-region-mark";
  mark.dataset.regionId = regionId;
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

function pointer(
  target: Element,
  type: string,
  init: MouseEventInit = {},
): void {
  target.dispatchEvent(
    new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, ...init }),
  );
}

it("outlines a live theory region and its code range, with four handles each", async () => {
  const wrapper = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 100);
  await settle();

  const theoryFrame = wrapper.get(".region-frame.is-theory");
  expect(theoryFrame.attributes("data-region-id")).toBe("reg_a");
  // Keep the original prose margins around the 300..450 mark.
  expect(theoryFrame.attributes("style")).toContain("left: 290px");
  expect(theoryFrame.attributes("style")).toContain("top: 82px");
  expect(theoryFrame.attributes("style")).toContain("width: 172px");
  expect(theoryFrame.attributes("style")).toContain("height: 48px");
  expect(theoryFrame.attributes("style")).toContain("--block-tone: var(--region-6)");
  expect(theoryFrame.findAll(".region-frame-handle")).toHaveLength(4);

  const codeFrame = wrapper.get(".region-frame.is-code");
  expect(codeFrame.attributes("data-link-id")).toBe("lnk_a");
  expect(codeFrame.attributes("style")).toContain("--block-tone: var(--region-6)");
  expect(codeFrame.findAll(".region-frame-handle")).toHaveLength(4);
  expect(wrapper.findAll(".unified-connectors path")).toHaveLength(1);
});

it("keeps a PDF frame on the linked column and clips it at the paper viewport", async () => {
  const wrapper = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  const reader = document.createElement("div");
  reader.className = "pdf-reader";
  const pages = document.createElement("div");
  pages.className = "pdf-pages";
  reader.append(pages);
  theory.append(reader);
  vi.spyOn(reader, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 90, 500, 450));
  vi.spyOn(pages, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 500, 1200));
  addRegion(pages, 100);
  await settle();
  const style = wrapper.get(".region-frame.is-theory").attributes("style");
  expect(style).toContain("left: 290px");
  expect(style).toContain("width: 172px");
  expect(style).toContain("top: 90px");
});

it("keeps names and locations outside overlapping frames and gives each frame one tab stop", async () => {
  const wrapper = mountWorkspace({
    regions: [
      { id: "reg_a", theory: { path: theoryPath }, label: "前向过程" },
      { id: "reg_b", theory: { path: theoryPath }, label: "手写梯度" },
    ],
    links: [
      { ...liveLink, id: "lnk_a", regionId: "reg_a" },
      {
        ...liveLink,
        id: "lnk_b",
        regionId: "reg_b",
        code: { path: "code/ddpm.py", start: 2, end: 2, snippet: "second" },
      },
    ],
  });
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 100, "reg_a");
  // The second frame starts 18px above its own mark, inside reg_a's content.
  addRegion(theory, 130, "reg_b");
  await settle();

  expect(wrapper.get(".pair-nav").text()).toContain("前向过程");
  expect(wrapper.get(".pair-nav .region-frame-range").text()).toBe("L1");
  expect(wrapper.findAll(".region-frame")).toHaveLength(4);
  for (const frame of wrapper.findAll(".region-frame")) {
    expect(frame.text()).toBe("");
    expect(frame.findAll('button:not([tabindex="-1"])')).toHaveLength(1);
    expect(frame.get(".region-frame-tab").attributes("aria-label")).toBeTruthy();
  }
  await wrapper.get('.region-frame.is-code[data-link-id="lnk_b"] .region-frame-tab').trigger("click");
  expect(wrapper.get(".pair-nav").text()).toContain("手写梯度");
});

it("dashes a stale pair and draws no connector or code frame for it", async () => {
  const wrapper = mountWorkspace({
    links: [
      {
        ...liveLink,
        code: { path: "code/ddpm.py", start: 1, end: 1, snippet: "no longer here" },
      },
    ],
  });
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 100);
  await settle();

  expect(wrapper.get(".region-frame.is-theory").classes()).toContain("is-dashed");
  expect(wrapper.findAll(".region-frame.is-code")).toHaveLength(0);
  expect(wrapper.findAll(".unified-connectors path")).toHaveLength(0);
});

it("highlights a pair from either frame and clears on pointer leave", async () => {
  const wrapper = mountWorkspace();
  await flushPromises();
  const { theory, code } = rects(wrapper);
  addRegion(theory, 100);
  await settle();

  pointer(theory, "pointermove", { clientX: 350, clientY: 110 });
  await nextTick();
  expect(wrapper.get(".region-frame.is-theory").classes()).toContain("is-active");
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(1);

  // Frame controls are overlay siblings: moving onto one leaves the pane, but the
  // pair must stay active or the handle would vanish under the pointer.
  const theoryHandle = wrapper.get(".region-frame.is-theory .region-frame-handle.is-se").element;
  pointer(theory, "pointerleave", { relatedTarget: theoryHandle });
  await nextTick();
  expect(wrapper.get(".region-frame.is-theory").classes()).toContain("is-active");
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(1);
  pointer(wrapper.get(".unified-frames").element, "pointerleave", { relatedTarget: code });
  await nextTick();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(0);

  pointer(code, "pointermove", { clientX: 600, clientY: 130 });
  await nextTick();
  expect(wrapper.get(".region-frame.is-code").classes()).toContain("is-active");
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(1);

  const codeHandle = wrapper.get(".region-frame.is-code .region-frame-handle.is-se").element;
  pointer(code, "pointerleave", { relatedTarget: codeHandle });
  await nextTick();
  expect(wrapper.get(".region-frame.is-code").classes()).toContain("is-active");
  pointer(wrapper.get(".unified-frames").element, "pointerleave", { relatedTarget: theory });
  await nextTick();
  expect(wrapper.findAll(".unified-connectors path.is-active")).toHaveLength(0);
});

it("persists a dragged frame size and restores it for the same project", async () => {
  const wrapper = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 100);
  await settle();

  const handle = wrapper.get(".region-frame.is-theory .region-frame-handle.is-se");
  const element = handle.element as HTMLElement & {
    setPointerCapture: (id: number) => void;
  };
  element.setPointerCapture = () => {};
  pointer(element, "pointerdown", { clientX: 462, clientY: 130 });
  pointer(element, "pointermove", { clientX: 482, clientY: 140 });
  pointer(element, "pointerup", { clientX: 482, clientY: 140 });
  await settle();
  // The frame grew with the pointer before the debounced save lands.
  expect(wrapper.get(".region-frame.is-theory").attributes("style")).toContain(
    "width: 192px",
  );

  await new Promise((resolve) => setTimeout(resolve, 300));
  const stored = JSON.parse(
    localStorage.getItem(`heron.region-frames:${root}`) ?? "{}",
  );
  expect(stored["region:reg_a"]).toEqual({ left: 10, top: 18, right: 32, bottom: 20 });

  wrapper.unmount();
  const reopened = mountWorkspace();
  await flushPromises();
  const reopenedTheory = rects(reopened).theory;
  addRegion(reopenedTheory, 100);
  await settle();
  const frame = reopened.get(".region-frame.is-theory");
  expect(frame.attributes("style")).toContain("width: 192px");
  expect(frame.attributes("style")).toContain("height: 58px");
});

it("nudges a frame edge from the keyboard and restores defaults on double click", async () => {
  const wrapper = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 100);
  await settle();

  const leftHandle = wrapper.get(".region-frame.is-theory .region-frame-handle.is-nw");
  await leftHandle.trigger("keydown", { key: "ArrowLeft" });
  await settle();
  expect(wrapper.get(".region-frame.is-theory").attributes("style")).toContain(
    "left: 286px",
  );

  await leftHandle.trigger("dblclick");
  await settle();
  expect(wrapper.get(".region-frame.is-theory").attributes("style")).toContain(
    "left: 290px",
  );
});

it("hides every frame when the toolbar toggle is switched off", async () => {
  const wrapper = mountWorkspace();
  await flushPromises();
  const { theory } = rects(wrapper);
  addRegion(theory, 100);
  await settle();
  expect(wrapper.findAll(".region-frame").length).toBeGreaterThan(0);

  const toggle = wrapper
    .findAll(".unified-tool-button")
    .find((button) => button.text() === "区域框");
  expect(toggle).toBeTruthy();
  await toggle!.trigger("click");
  await settle();

  expect(wrapper.findAll(".region-frame")).toHaveLength(0);
  expect(localStorage.getItem("heron.region-frames-enabled")).toBe("0");
});
