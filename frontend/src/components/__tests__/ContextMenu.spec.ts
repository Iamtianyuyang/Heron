import { nextTick } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, mount } from "@vue/test-utils";
import ContextMenu, {
  type ContextMenuAction,
  type ContextMenuEntry,
  type ContextMenuState,
} from "../ContextMenu.vue";

enableAutoUnmount(afterEach);

const originalViewport = {
  width: window.innerWidth,
  height: window.innerHeight,
};

afterEach(() => {
  document.body.innerHTML = "";
  Object.defineProperty(window, "innerWidth", {
    configurable: true,
    value: originalViewport.width,
  });
  Object.defineProperty(window, "innerHeight", {
    configurable: true,
    value: originalViewport.height,
  });
  vi.restoreAllMocks();
});

function rect(width: number, height: number): DOMRect {
  return {
    x: 0,
    y: 0,
    width,
    height,
    top: 0,
    left: 0,
    right: width,
    bottom: height,
    toJSON: () => ({}),
  } as DOMRect;
}

function action(
  id: string,
  label: string,
  select: () => void | Promise<void> = vi.fn(),
  extra: Partial<ContextMenuAction> = {},
): ContextMenuAction {
  return { id, label, select, ...extra };
}

function makeState(
  items: ContextMenuEntry[],
  overrides: Partial<ContextMenuState> = {},
): ContextMenuState {
  const trigger = document.createElement("button");
  trigger.textContent = "trigger";
  document.body.appendChild(trigger);
  return {
    anchor: { x: 40, y: 50 },
    items,
    returnFocus: trigger,
    ariaLabel: "文件操作",
    ...overrides,
  };
}

function mountMenu(state: ContextMenuState) {
  return mount(ContextMenu, {
    props: { state },
    attachTo: document.body,
  });
}

function menuElement(): HTMLElement {
  const menu = document.querySelector<HTMLElement>('[role="menu"]');
  if (!menu) {
    throw new Error("menu was not rendered");
  }
  return menu;
}

function menuItems(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
}

function itemByLabel(label: string): HTMLElement {
  const item = menuItems().find(
    (candidate) =>
      candidate.querySelector(".context-menu-label")?.textContent === label,
  );
  if (!item) {
    throw new Error(`menu item not found: ${label}`);
  }
  return item;
}

async function settle(): Promise<void> {
  await nextTick();
  await nextTick();
}

async function press(
  key: string,
  init: KeyboardEventInit = {},
): Promise<KeyboardEvent> {
  const event = new KeyboardEvent("keydown", {
    key,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  menuElement().dispatchEvent(event);
  await nextTick();
  return event;
}

async function pressSubmenu(
  key: string,
  init: KeyboardEventInit = {},
): Promise<KeyboardEvent> {
  const submenu = document.querySelector<HTMLElement>(".context-submenu");
  if (!submenu) {
    throw new Error("submenu was not rendered");
  }
  const event = new KeyboardEvent("keydown", {
    key,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  submenu.dispatchEvent(event);
  await nextTick();
  return event;
}

describe("ContextMenu", () => {
  it("renders menu semantics, focuses the first item, and describes disabled items", async () => {
    const select = vi.fn();
    const state = makeState([
      action("open", "打开", select),
      { kind: "separator", id: "separator-1" },
      action("copy", "复制项目路径"),
      action("binary", "不可用操作", vi.fn(), {
        disabledReason: "该文件不是可预览的文本文件",
      }),
    ]);
    mountMenu(state);
    await settle();

    const menu = menuElement();
    expect(menu.getAttribute("role")).toBe("menu");
    expect(menu.getAttribute("aria-label")).toBe("文件操作");
    expect(menu.querySelector('[role="separator"]')).not.toBeNull();
    expect(menuItems().map((item) => item.textContent?.trim())).toHaveLength(3);
    expect(document.activeElement).toBe(itemByLabel("打开"));

    const disabled = itemByLabel("不可用操作");
    expect(disabled.getAttribute("aria-disabled")).toBe("true");
    const reasonId = disabled.getAttribute("aria-describedby");
    expect(reasonId).not.toBeNull();
    expect(document.getElementById(reasonId ?? "")?.textContent).toContain(
      "不是可预览的文本文件",
    );
  });

  it("cycles with arrows, Home, End, and supports typeahead-free focus restoration", async () => {
    const state = makeState([
      action("a", "动作一"),
      action("b", "动作二"),
      action("c", "动作三"),
    ]);
    mountMenu(state);
    await settle();

    expect(document.activeElement).toBe(itemByLabel("动作一"));
    await press("ArrowDown");
    expect(document.activeElement).toBe(itemByLabel("动作二"));
    await press("ArrowUp");
    expect(document.activeElement).toBe(itemByLabel("动作一"));
    await press("ArrowUp");
    expect(document.activeElement).toBe(itemByLabel("动作三"));
    await press("ArrowDown");
    expect(document.activeElement).toBe(itemByLabel("动作一"));
    await press("End");
    expect(document.activeElement).toBe(itemByLabel("动作三"));
    await press("Home");
    expect(document.activeElement).toBe(itemByLabel("动作一"));
  });

  it("opens a submenu by click, activates a child, and restores the trigger", async () => {
    const select = vi.fn();
    const state = makeState([
      action("a", "动作一"),
      {
        id: "more",
        label: "更多",
        children: [
          action("child", "子动作", select),
          action("disabled-child", "禁用子项", vi.fn(), {
            disabledReason: "当前不可用",
          }),
        ],
      },
    ]);
    const wrapper = mountMenu(state);
    await settle();

    const parent = itemByLabel("更多");
    expect(parent.getAttribute("aria-haspopup")).toBe("menu");
    expect(parent.getAttribute("aria-expanded")).toBe("false");
    parent.click();
    await settle();

    expect(parent.getAttribute("aria-expanded")).toBe("true");
    const submenu = document.querySelector<HTMLElement>(".context-submenu");
    expect(submenu).not.toBeNull();
    expect(submenu?.querySelectorAll("[data-context-subaction]")).toHaveLength(2);
    const disabled = itemByLabel("禁用子项");
    expect(disabled.getAttribute("aria-disabled")).toBe("true");
    expect(
      document.getElementById(disabled.getAttribute("aria-describedby") ?? "")?.textContent,
    ).toContain("当前不可用");

    itemByLabel("子动作").click();
    await nextTick();
    expect(select).toHaveBeenCalledTimes(1);
    expect(wrapper.emitted("close")).toHaveLength(1);
    expect(document.activeElement).toBe(state.returnFocus);
    expect(document.querySelector(".context-submenu")).toBeNull();
  });

  it("navigates into and out of a submenu with the keyboard", async () => {
    const state = makeState([
      action("a", "动作一"),
      {
        id: "more",
        label: "更多",
        children: [action("child-a", "子动作一"), action("child-b", "子动作二")],
      },
    ]);
    mountMenu(state);
    await settle();

    await press("End");
    expect(document.activeElement).toBe(itemByLabel("更多"));
    await press("ArrowRight");
    await settle();
    expect(document.activeElement).toBe(itemByLabel("子动作一"));

    await pressSubmenu("ArrowDown");
    expect(document.activeElement).toBe(itemByLabel("子动作二"));
    await pressSubmenu("Home");
    expect(document.activeElement).toBe(itemByLabel("子动作一"));

    await pressSubmenu("ArrowLeft");
    expect(document.activeElement).toBe(itemByLabel("更多"));
    expect(document.querySelector(".context-submenu")).toBeNull();

    await press("ArrowRight");
    await settle();
    await pressSubmenu("Escape");
    expect(document.activeElement).toBe(itemByLabel("更多"));
    expect(document.querySelector(".context-submenu")).toBeNull();
    expect(document.querySelector('[role="menu"]')).not.toBeNull();
  });

  it("dismisses the menu and its submenu on an outside pointerdown", async () => {
    const wrapper = mountMenu(
      makeState([
        {
          id: "more",
          label: "更多",
          children: [action("child", "子动作")],
        },
      ]),
    );
    await settle();
    itemByLabel("更多").click();
    await settle();
    expect(document.querySelector(".context-submenu")).not.toBeNull();

    document.body.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    await nextTick();
    expect(wrapper.emitted("close")).toHaveLength(1);
    expect(document.querySelector(".context-submenu")).toBeNull();
  });

  it("activates with Enter or Space and closes immediately", async () => {    const enter = vi.fn();
    const enterState = makeState([
      action("a", "第一项"),
      action("b", "第二项", enter),
    ]);
    const enterWrapper = mountMenu(enterState);
    await settle();
    await press("ArrowDown");
    await press("Enter");
    expect(enter).toHaveBeenCalledTimes(1);
    expect(enterWrapper.emitted("close")).toHaveLength(1);
    expect(document.activeElement).toBe(enterState.returnFocus);
    enterWrapper.unmount();

    const space = vi.fn();
    const spaceState = makeState([action("a", "第一项", space)]);
    const spaceWrapper = mountMenu(spaceState);
    await settle();
    await press(" ");
    expect(space).toHaveBeenCalledTimes(1);
    expect(spaceWrapper.emitted("close")).toHaveLength(1);
  });

  it("closes async actions without waiting and keeps disabled items inert", async () => {
    let resolveAction: () => void = () => undefined;
    const pending = new Promise<void>((resolve) => {
      resolveAction = resolve;
    });
    const select = vi.fn(() => pending);
    const wrapper = mountMenu(makeState([action("slow", "异步动作", select)]));
    await settle();

    itemByLabel("异步动作").click();
    await nextTick();
    expect(select).toHaveBeenCalledTimes(1);
    expect(wrapper.emitted("close")).toHaveLength(1);
    resolveAction();
    wrapper.unmount();

    const onDisabled = vi.fn();
    const disabledWrapper = mountMenu(
      makeState([
        action("disabled", "禁用动作", onDisabled, {
          disabledReason: "当前不可用",
        }),
      ]),
    );
    await settle();
    await press("Enter");
    expect(onDisabled).not.toHaveBeenCalled();
    expect(disabledWrapper.emitted("close")).toBeUndefined();
  });

  it("closes with Escape and restores the trigger", async () => {
    const state = makeState([action("a", "动作一")]);
    const trigger = state.returnFocus as HTMLElement;
    const wrapper = mountMenu(state);
    await settle();
    await press("Escape");
    expect(wrapper.emitted("close")).toHaveLength(1);
    expect(document.activeElement).toBe(trigger);
  });

  it("closes with Tab and Shift+Tab without preventing natural focus movement", async () => {
    for (const shiftKey of [false, true]) {
      const state = makeState([action("a", "动作一")]);
      const wrapper = mountMenu(state);
      await settle();
      const event = await press("Tab", { shiftKey });
      expect(event.defaultPrevented).toBe(false);
      expect(wrapper.emitted("close")).toHaveLength(1);
      wrapper.unmount();
    }
  });

  it("dismisses on outside pointerdown, scroll, resize, and window blur", async () => {
    const events: Array<() => void> = [
      () =>
        document.body.dispatchEvent(
          new MouseEvent("pointerdown", { bubbles: true }),
        ),
      () => window.dispatchEvent(new Event("scroll")),
      () => window.dispatchEvent(new Event("resize")),
      () => window.dispatchEvent(new Event("blur")),
    ];
    for (const emitEvent of events) {
      const wrapper = mountMenu(makeState([action("a", "动作一")]));
      await settle();
      emitEvent();
      await nextTick();
      expect(wrapper.emitted("close")).toHaveLength(1);
      wrapper.unmount();
    }
  });

  it("does not dismiss on a pointerdown inside the menu", async () => {
    const wrapper = mountMenu(makeState([action("a", "动作一")]));
    await settle();
    itemByLabel("动作一").dispatchEvent(
      new MouseEvent("pointerdown", { bubbles: true }),
    );
    await nextTick();
    expect(wrapper.emitted("close")).toBeUndefined();
  });

  it("closes when focus moves to an external Ctrl+K-style control", async () => {
    const external = document.createElement("input");
    external.setAttribute("aria-label", "全局搜索");
    document.body.appendChild(external);
    const wrapper = mountMenu(makeState([action("a", "动作一")]));
    await settle();
    external.focus();
    await nextTick();
    expect(wrapper.emitted("close")).toHaveLength(1);
    expect(document.activeElement).toBe(external);
  });

  it("ignores scroll inside the menu and keeps keyboard navigation working", async () => {
    const wrapper = mountMenu(
      makeState([
        action("a", "动作一"),
        action("b", "动作二"),
        action("c", "动作三"),
      ]),
    );
    await settle();
    menuElement().dispatchEvent(new Event("scroll"));
    await nextTick();
    expect(wrapper.emitted("close")).toBeUndefined();
    await press("End");
    expect(document.activeElement).toBe(itemByLabel("动作三"));
  });

  it("places the menu down-right when it fits", async () => {
    Object.defineProperty(window, "innerWidth", {
      configurable: true,
      value: 800,
    });
    Object.defineProperty(window, "innerHeight", {
      configurable: true,
      value: 600,
    });
    const wrapper = mountMenu(
      makeState([action("a", "动作一")], { anchor: { x: 300, y: 200 } }),
    );
    const menu = menuElement();
    menu.getBoundingClientRect = () => rect(120, 100);
    await settle();
    expect(menu.style.left).toBe("300px");
    expect(menu.style.top).toBe("200px");
    wrapper.unmount();
  });

  it("flips at the right and bottom edges", async () => {
    Object.defineProperty(window, "innerWidth", {
      configurable: true,
      value: 800,
    });
    Object.defineProperty(window, "innerHeight", {
      configurable: true,
      value: 600,
    });
    const wrapper = mountMenu(
      makeState([action("a", "动作一")], { anchor: { x: 760, y: 560 } }),
    );
    const menu = menuElement();
    const measure = vi.fn(() => rect(120, 100));
    menu.getBoundingClientRect = measure;
    await settle();
    expect(measure).toHaveBeenCalled();
    expect(menu.style.left).toBe("640px");
    expect(menu.style.top).toBe("460px");
    wrapper.unmount();
  });

  it("clamps to all four viewport edges with an 8px margin", async () => {
    Object.defineProperty(window, "innerWidth", {
      configurable: true,
      value: 800,
    });
    Object.defineProperty(window, "innerHeight", {
      configurable: true,
      value: 600,
    });

    const topLeftWrapper = mountMenu(
      makeState([action("a", "动作一")], { anchor: { x: 2, y: 3 } }),
    );
    const topLeftMenu = menuElement();
    topLeftMenu.getBoundingClientRect = () => rect(120, 100);
    await settle();
    expect(topLeftMenu.style.left).toBe("8px");
    expect(topLeftMenu.style.top).toBe("8px");
    topLeftWrapper.unmount();

    const bottomRightWrapper = mountMenu(
      makeState([action("a", "动作一")], { anchor: { x: 799, y: 599 } }),
    );
    const bottomRightMenu = menuElement();
    bottomRightMenu.getBoundingClientRect = () => rect(120, 100);
    await settle();
    expect(bottomRightMenu.style.left).toBe("672px");
    expect(bottomRightMenu.style.top).toBe("492px");
    bottomRightWrapper.unmount();
  });

  it("replaces state, refocuses the first item, and updates the accessible label", async () => {
    const wrapper = mountMenu(makeState([action("a", "旧动作")]));
    await settle();
    await wrapper.setProps({
      state: makeState([action("b", "新动作一"), action("c", "新动作二")], {
        ariaLabel: "目录操作",
        anchor: { x: 70, y: 90 },
      }),
    });
    await settle();
    expect(menuElement().getAttribute("aria-label")).toBe("目录操作");
    expect(document.activeElement).toBe(itemByLabel("新动作一"));
    expect(menuElement().style.left).toBe("70px");
  });
});
