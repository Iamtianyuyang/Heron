import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { nextTick, reactive } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import UnifiedWorkspace from "../UnifiedWorkspace.vue";
import SourcePanel from "../../panels/SourcePanel.vue";
import { useWorkMode, WorkModeKey } from "../../composables/useWorkMode";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";

vi.mock("../../panels/SourcePanel.vue", () => ({
  default: { props: ["embedded", "revealTarget"], render: () => null },
}));
vi.mock("../../panels/TheoryPanel.vue", () => ({ default: { render: () => null } }));
enableAutoUnmount(afterEach);
afterEach(() => {
  localStorage.clear();
  vi.unstubAllGlobals();
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function mountWorkspace({
  workspace = { state: { project: { root: "fixture" } } },
  bridge = { mode: "unavailable" },
}: { workspace?: object; bridge?: object } = {}) {
  return mount(UnifiedWorkspace, {
    attachTo: document.body,
    global: {
      provide: {
        [WorkModeKey]: useWorkMode(),
        [WorkspaceKey]: workspace,
        [BridgeKey]: bridge,
      },
    },
  });
}

it("restores the resized split and keyboard focus after collapsing", async () => {
  const wrapper = mountWorkspace();
  const selector = '[role="separator"]';
  await wrapper.get(selector).trigger("keydown", { key: "ArrowLeft" });
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("47");
  await wrapper.get(selector).trigger("keydown", { key: "End" });
  const restore = wrapper.get('button[aria-label="展开代码窗格"]');
  expect(document.activeElement).toBe(restore.element);
  expect(localStorage.getItem("heron.collapse:fixture:theory")).toBe("right");
  await restore.trigger("click");
  expect(document.activeElement).toBe(wrapper.get(selector).element);
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("47");
});

it("uses a single readable pane and its switch when the measured center is too narrow", async () => {
  let notify!: (entries: { target: Element; contentRect: { width: number } }[]) => void;
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: typeof notify) {
        notify = callback;
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  const wrapper = mountWorkspace();
  const panes = wrapper.get(".unified-panes").element;
  Object.defineProperty(panes, "clientWidth", { value: 888, configurable: true });
  notify([{ target: panes, contentRect: { width: 888 } }]);
  await nextTick();
  expect(wrapper.find(".unified-view-switch").exists()).toBe(true);
  expect(wrapper.get("#unified-theory-pane").isVisible()).toBe(true);
  expect(wrapper.get("#unified-code-pane").isVisible()).toBe(false);

  await wrapper.get('.unified-view-switch button:nth-child(2)').trigger("click");
  expect(wrapper.get("#unified-code-pane").isVisible()).toBe(true);
  expect(wrapper.get("#unified-theory-pane").isVisible()).toBe(false);
  expect(
    wrapper.get('.unified-view-switch button:nth-child(2)').attributes("aria-pressed"),
  ).toBe("true");
  await wrapper.get('.unified-view-switch button:nth-child(1)').trigger("click");
  expect(wrapper.get("#unified-theory-pane").isVisible()).toBe(true);

  notify([{ target: panes, contentRect: { width: 895 } }]);
  await nextTick();
  expect(wrapper.find(".unified-rail").exists()).toBe(false);
  notify([{ target: panes, contentRect: { width: 896 } }]);
  await nextTick();
  expect(wrapper.find(".unified-rail").exists()).toBe(true);
  expect(wrapper.find(".unified-view-switch").exists()).toBe(false);
  notify([{ target: panes, contentRect: { width: 960 } }]);
  await nextTick();
  expect(wrapper.find(".unified-rail").exists()).toBe(true);
  expect(wrapper.get("#unified-theory-pane").isVisible()).toBe(true);
  expect(wrapper.get("#unified-code-pane").isVisible()).toBe(true);
  expect(localStorage.getItem("heron.split:fixture:theory")).toBeNull();

  notify([{ target: panes, contentRect: { width: 1100 } }]);
  await nextTick();
  expect(wrapper.find(".unified-view-switch").exists()).toBe(false);
  expect(wrapper.get("#unified-theory-pane").isVisible()).toBe(true);
  expect(wrapper.get("#unified-code-pane").isVisible()).toBe(true);
  expect(wrapper.get('[role="separator"]').attributes("aria-valuenow")).toBe("50");
  const railSplit = (panes as HTMLElement).style.gridTemplateColumns;
  expect(Number(railSplit.match(/([\d.]+)fr/)?.[1])).toBeCloseTo(0.5);
});

it("keeps keyboard focus on a visible pane control when the center becomes constrained", async () => {
  let notify!: (entries: { target: Element; contentRect: { width: number } }[]) => void;
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: typeof notify) {
        notify = callback;
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  const wrapper = mountWorkspace();
  const panes = wrapper.get(".unified-panes").element;
  Object.defineProperty(panes, "clientWidth", { value: 1100, configurable: true });
  notify([{ target: panes, contentRect: { width: 1100 } }]);
  await nextTick();
  (wrapper.get('[role="separator"]').element as HTMLElement).focus();
  notify([{ target: panes, contentRect: { width: 880 } }]);
  await nextTick();
  await nextTick();
  expect(document.activeElement).toBe(
    wrapper.get('.unified-view-switch button:nth-child(1)').element,
  );
  notify([{ target: panes, contentRect: { width: 1100 } }]);
  await nextTick();
  await nextTick();
  expect(document.activeElement).toBe(wrapper.get('[role="separator"]').element);

  const focusedCode = document.createElement("button");
  wrapper.get("#unified-code-pane").element.appendChild(focusedCode);
  focusedCode.focus();
  notify([{ target: panes, contentRect: { width: 880 } }]);
  await nextTick();
  expect(wrapper.get("#unified-code-pane").isVisible()).toBe(true);
  expect(document.activeElement).toBe(focusedCode);
  expect(localStorage.getItem("heron.workmode:fixture")).toBeNull();

  window.dispatchEvent(new Event("heron-focus-region"));
  await nextTick();
  await nextTick();
  expect(wrapper.get("#unified-theory-pane").isVisible()).toBe(true);
  expect(document.activeElement).toBe(wrapper.get('[aria-label="显示理论文档"]').element);
  expect(localStorage.getItem("heron.workmode:fixture")).toBeNull();
});

it("collapses the theory pane on Enter and resets the split on double click", async () => {
  const wrapper = mountWorkspace();
  const selector = '[role="separator"]';
  await wrapper.get(selector).trigger("keydown", { key: "ArrowLeft" });
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("47");
  await wrapper.get(selector).trigger("dblclick");
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("50");
  await wrapper.get(selector).trigger("keydown", { key: "Enter" });
  const restore = wrapper.get('button[aria-label="展开理论窗格"]');
  await restore.trigger("click");
  expect(wrapper.get(selector).attributes("aria-valuenow")).toBe("50");
});

it("tracks the split without rewrapping on every move and only saves on release", async () => {
  vi.useFakeTimers({toFake:["setTimeout","clearTimeout"]});
  try {
    const wrapper = mountWorkspace();
    const panes = wrapper.get(".unified-panes").element as HTMLElement;
    const bounds = vi.spyOn(panes,"getBoundingClientRect").mockReturnValue(new DOMRect(120,60,2000,800));
    const divider = wrapper.get('[role="separator"]');
    Object.defineProperty(divider.element, "setPointerCapture", { value: vi.fn() });
    const begin = () => divider.trigger("pointerdown",{ pointerId: 1, button: 0, clientY: 400 });
    const move = (x: number) => divider.trigger("pointermove",{pointerId: 1, clientX: 120+x});
    const original = panes.style.gridTemplateColumns;
    await begin();
    const initial = bounds.mock.calls.length;
    await move(1352);
    await move(1494);
    expect(bounds.mock.calls.length).toBe(initial);
    expect(wrapper.get(".split-guide").text()).toContain("原文 75% · 代码 25%");
    expect(panes.style.gridTemplateColumns).toBe(original);
    await vi.advanceTimersByTimeAsync(190);
    expect(panes.style.gridTemplateColumns).toBe(original);
    await vi.advanceTimersByTimeAsync(120);
    expect(panes.style.gridTemplateColumns).toContain("0.75fr");
    expect(localStorage.getItem("heron.split:fixture:theory")).toBeNull();
    await move(24);
    expect(wrapper.get(".split-guide").text()).toBe("松开收起原文");
    window.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape"}));
    await vi.advanceTimersByTimeAsync(300);
    expect(panes.style.gridTemplateColumns).toBe(original);
    expect(wrapper.find(".split-guide").exists()).toBe(false);
    expect(localStorage.getItem("heron.split:fixture:theory")).toBeNull();
    await begin();
    await move(1494);
    await divider.trigger("pointerup", {pointerId:1,clientX:1614});
    await vi.advanceTimersByTimeAsync(300);
    expect(localStorage.getItem("heron.split:fixture:theory")).toBe("0.75");
    expect(panes.style.gridTemplateColumns).toContain("0.75fr");
  } finally {
    vi.useRealTimers();
  }
});

it("uses the release position and keeps a captured split independent of other inputs", async () => {
  const wrapper = mountWorkspace();
  const panes = wrapper.get(".unified-panes").element;
  vi.spyOn(panes, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 0, 2000, 800));
  const divider = wrapper.get('[role="separator"]');
  Object.defineProperty(divider.element, "setPointerCapture", { value: vi.fn() });
  const pointer = (type: string, x: number, id = 7) =>
    divider.trigger(type, { pointerId: id, button: 0, clientX: 100 + x, clientY: 200 });
  const key = "heron.split:fixture:theory";
  await pointer("pointerdown",1001);
  await pointer("pointerup",1001);
  expect(localStorage.getItem(key)).toBeNull();
  await pointer("pointerdown",1000);
  await pointer("pointerup",1494);
  expect(localStorage.getItem(key)).toBe("0.75");
  await pointer("pointerdown",1494);
  await pointer("pointermove",1990);
  await pointer("pointerup",1000);
  expect(localStorage.getItem(key)).toBe("0.5");
  expect(divider.attributes("aria-valuenow")).toBe("50");
  await pointer("pointerdown",1000);
  await pointer("pointermove",1494);
  await pointer("lostpointercapture",1494,8);
  await pointer("pointercancel",1494,8);
  expect(wrapper.find(".split-guide").exists()).toBe(true);
  for (const key of ["ArrowRight","Home","End","Enter"]) await divider.trigger("keydown", { key });
  expect(wrapper.find(".split-guide").exists()).toBe(true);
  expect(localStorage.getItem(key)).toBe("0.5");
  window.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape"}));
  await pointer("pointerup",1494);
  expect(wrapper.find(".split-guide").exists()).toBe(false);
  expect(divider.attributes("aria-valuenow")).toBe("50");
  await pointer("pointerdown",1000);
  await pointer("pointermove",1494);
  await pointer("lostpointercapture",1494);
  expect(wrapper.find(".split-guide").exists()).toBe(false);
  expect(localStorage.getItem(key)).toBe("0.5");
});

it("can reverse an edge drag before release and restores the last expanded width", async () => {
  const wrapper = mountWorkspace();
  const panes = wrapper.get(".unified-panes").element;
  vi.spyOn(panes, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 2000, 100));
  const divider = wrapper.get('[role="separator"]');
  Object.defineProperty(divider.element, "setPointerCapture", { value: vi.fn() });
  const pointerId = 1;
  await divider.trigger("pointerdown", { pointerId, button: 0 });
  await divider.trigger("pointermove", { pointerId, clientX: 1960 });
  expect(divider.attributes("aria-valuenow")).toBe("90");
  await divider.trigger("pointermove", { pointerId, clientX: 1494 });
  await divider.trigger("pointerup", { pointerId, clientX:1494 });
  expect(divider.attributes("aria-valuenow")).toBe("75");
  await divider.trigger("pointerdown", { pointerId, button: 0 });
  await divider.trigger("pointermove", { pointerId, clientX: 1960 });
  await divider.trigger("pointerup", { pointerId, clientX:1960 });
  await wrapper.get('button[aria-label="展开代码窗格"]').trigger("click");
  expect(wrapper.get('[role="separator"]').attributes("aria-valuenow")).toBe("75");
});

it("does not let an older registry load replace the latest project", async () => {
  let finishOld!: (value: unknown) => void;
  const oldLoad = new Promise((resolve) => { finishOld = resolve; });
  const theoryPath = "theory/a.md";
  const makeView = (path: string) => ({ file: {
    regions: [{ id: "reg_a", theory: { path: theoryPath } }],
    links: [{ id: "lnk_a", regionId: "reg_a", muted: false, code: { path, start: 1, end: 1, snippet: "target" } }],
  } });
  const selectCode = vi.fn();
  const loadTheoryLinks = vi.fn().mockReturnValueOnce(oldLoad).mockResolvedValue(makeView("code/new.py"));
  const wrapper = mountWorkspace({
    workspace: { state: { project: { root: "fixture" }, theoryPath }, selectCode },
    bridge: { loadTheoryLinks, readProjectFile: async () => ({ content: "target" }) },
  });
  window.dispatchEvent(new Event("heron-links-changed"));
  await flushPromises();
  finishOld(makeView("code/old.py"));
  await flushPromises();
  const pane = wrapper.get("#unified-theory-pane");
  vi.spyOn(pane.element, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 100));
  const mark = document.createElement("span");
  mark.className = "theory-region-mark";
  mark.dataset.regionId = "reg_a";
  vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 30, 100, 10));
  pane.element.append(mark);
  mark.dispatchEvent(new Event("scroll"));
  await new Promise<void>((resolve) => window.requestAnimationFrame(() => resolve()));
  await flushPromises();
  expect(selectCode).toHaveBeenCalledExactlyOnceWith("code/new.py");
});

it("keeps the latest project's links when an older load fails", async () => {
  const theoryPath = "theory/a.md";
  const state = reactive({ project: { root: "project-a" }, theoryPath });
  const oldLoad = deferred<unknown>();
  const loadTheoryLinks = vi.fn()
    .mockReturnValueOnce(oldLoad.promise)
    .mockResolvedValueOnce({ file: {
      regions: [{ id: "reg_a", theory: { path: theoryPath } }],
      links: [{ id: "lnk_a", regionId: "reg_a", muted: false, code: { path: "code/new.py", start: 1, end: 1, snippet: "target" } }],
    } });
  const wrapper = mountWorkspace({ workspace: { state }, bridge: { loadTheoryLinks } });
  await flushPromises();
  state.project = { root: "project-b" };
  await flushPromises();
  const setup = (wrapper.vm.$ as unknown as { setupState: { linksView: { file: { links: { code: { path: string } }[] } } | null } }).setupState;
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");
  oldLoad.reject(new Error("old project failed"));
  await flushPromises();
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");
});

it("manual file selection cancels a slow theory follow", async () => {
  const theoryPath = "theory/a.md";
  const state = reactive({
    project: { root: "fixture" },
    theoryPath,
    selectedPath: "code/start.py",
  });
  const selectCode = vi.fn();
  const read = deferred<{ content: string }>();
  let readStarted!: () => void;
  const started = new Promise<void>((resolve) => { readStarted = resolve; });
  const readProjectFile = vi.fn(() => {
    readStarted();
    return read.promise;
  });
  const wrapper = mountWorkspace({
    workspace: { state, selectCode },
    bridge: {
      readProjectFile,
      loadTheoryLinks: async () => ({ file: {
        regions: [{ id: "reg_a", theory: { path: theoryPath } }],
        links: [{ id: "lnk_a", regionId: "reg_a", muted: false, code: { path: "code/a.py", start: 1, end: 1, snippet: "target" } }],
      } }),
    },
  });
  await flushPromises();
  const pane = wrapper.get("#unified-theory-pane");
  vi.spyOn(pane.element, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 100));
  const mark = document.createElement("span");
  mark.className = "theory-region-mark";
  mark.dataset.regionId = "reg_a";
  vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 30, 100, 10));
  pane.element.append(mark);
  mark.dispatchEvent(new Event("scroll"));
  await new Promise<void>((resolve) => window.requestAnimationFrame(() => resolve()));
  await started;
  state.selectedPath = "code/manual.py";
  await nextTick();
  read.resolve({ content: "target" });
  await flushPromises();
  await new Promise<void>((resolve) => window.requestAnimationFrame(() => resolve()));
  expect(selectCode).not.toHaveBeenCalled();
});

it("does not follow a stale code snippet", async () => {
  const selectCode = vi.fn();
  const theoryPath = "theory/a.md";
  const wrapper = mountWorkspace({
    workspace: { state: { project: { root: "fixture" }, theoryPath }, selectCode },
    bridge: {
      readProjectFile: async () => ({ content: "changed" }),
      loadTheoryLinks: async () => ({ file: {
        regions: [{ id: "reg_a", theory: { path: theoryPath } }],
        links: [{ id: "lnk_a", regionId: "reg_a", muted: false, code: { path: "code/a.py", start: 1, end: 1, snippet: "original" } }],
      } }),
    },
  });
  await flushPromises();
  const pane = wrapper.get("#unified-theory-pane");
  vi.spyOn(pane.element, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 100));
  const mark = document.createElement("span");
  mark.className = "theory-region-mark";
  mark.dataset.regionId = "reg_a";
  vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 30, 100, 10));
  pane.element.append(mark);
  mark.dispatchEvent(new Event("scroll"));
  await new Promise<void>((resolve) => window.requestAnimationFrame(() => resolve()));
  await flushPromises();
  expect(selectCode).not.toHaveBeenCalled();
});

it.each(["unlinked", "muted"])("follows the next linked region when the first is %s", async (firstRegion) => {
  const theoryPath = "theory/ddpm.md";
  const selectCode = vi.fn();
  const wrapper = mountWorkspace({
    workspace: { state: { project: { root: "fixture" }, theoryPath }, selectCode },
    bridge: {
      readProjectFile: async () => ({ content: `${"\n".repeat(169)}target` }),
      loadTheoryLinks: async () => ({
        file: {
          regions: ["reg_forward", "reg_training"].map((id) => ({ id, theory: { path: theoryPath } })),
          links: [
            { regionId: "reg_training", muted: false, code: { path: "code/ddpm.py", start: 167, end: 167, snippet: "target" } },
            ...(firstRegion === "muted"
              ? [{ regionId: "reg_forward", muted: true, code: { path: "code/ddpm.py", start: 1 } }]
              : []),
          ],
        },
      }),
    },
  });
  await flushPromises();
  const pane = wrapper.get("#unified-theory-pane");
  vi.spyOn(pane.element, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 100));
  const reader = document.createElement("div");
  pane.element.append(reader);
  for (const [id, top] of [["reg_forward", 30], ["reg_training", 50]] as const) {
    const mark = document.createElement("span");
    mark.className = "theory-region-mark";
    mark.dataset.regionId = id;
    vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(new DOMRect(0, top, 100, 10));
    reader.append(mark);
  }
  reader.dispatchEvent(new Event("scroll"));
  await new Promise<void>((resolve) => window.requestAnimationFrame(() => resolve()));
  await flushPromises();
  expect(selectCode).toHaveBeenCalledExactlyOnceWith("code/ddpm.py");
  expect(wrapper.getComponent(SourcePanel).props("revealTarget")).toEqual({
    regionId: "reg_training",
    path: "code/ddpm.py",
    start: 170,
  });
});
