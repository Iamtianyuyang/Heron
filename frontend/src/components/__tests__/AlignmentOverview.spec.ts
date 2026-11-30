import { nextTick } from "vue";
import { afterEach, describe, expect, it } from "vitest";
import { enableAutoUnmount, mount } from "@vue/test-utils";
import AlignmentOverview from "../AlignmentOverview.vue";
import type { TheoryLinksFile } from "../../lib/types";

enableAutoUnmount(afterEach);

function quote(text: string) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
}

const file: TheoryLinksFile = {
  schema: 2,
  regions: [
    {
      id: "reg_train",
      parentId: null,
      theory: {
        path: "theory/ddpm.md",
        heading: [],
        start: quote("训练目标"),
        end: quote("训练目标"),
      },
      kind: "objective",
      label: "训练目标",
      summary: "",
      source: "user",
      review: "confirmed",
      muted: false,
      color: 2,
      createdAt: "",
      updatedAt: "",
    },
  ],
  links: [],
  evidence: [],
};

function reviewFile(): TheoryLinksFile {
  return {
    ...file,
    links: [
      {
        id: "lnk_muted",
        regionId: "reg_train",
        role: "implements",
        theory: { path: "theory/ddpm.md", heading: [], quote: quote("被忽略的段落") },
        code: { path: "code/a.py", symbol: null, language: "python", start: 3, end: 4, snippet: "", hash: "sha256:1" },
        note: "", source: "user", review: "confirmed", muted: true, createdAt: "", updatedAt: "",
      },
      {
        id: "lnk_loose",
        regionId: null,
        role: "implements",
        theory: { path: "theory/ddpm.md", heading: [], quote: quote("没有区域的段落") },
        code: { path: "code/b.py", symbol: null, language: "python", start: 7, end: 8, snippet: "", hash: "sha256:2" },
        note: "", source: "user", review: "confirmed", muted: false, createdAt: "", updatedAt: "",
      },
    ],
  };
}

function mountReview() {
  return mount(AlignmentOverview, {
    attachTo: document.body,
    props: { file: reviewFile(), paths: ["theory/ddpm.md"] },
    global: { stubs: { teleport: true } },
  });
}

async function settle() {
  await nextTick();
  await nextTick();
}

function menuItems(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
}

function itemByLabel(label: string): HTMLElement {
  const item = menuItems().find(
    (candidate) => candidate.querySelector(".context-menu-label")?.textContent === label,
  );
  if (!item) {
    throw new Error(`menu item not found: ${label}`);
  }
  return item;
}

function labels(): string[] {
  return menuItems().map(
    (item) => item.querySelector(".context-menu-label")?.textContent ?? "",
  );
}

async function openContextMenu(element: HTMLElement) {
  element.dispatchEvent(new MouseEvent("contextmenu", {
    bubbles: true,
    cancelable: true,
    clientX: 40,
    clientY: 50,
  }));
  await settle();
}

function mountOverview() {
  return mount(AlignmentOverview, {
    props: {
      file,
      paths: ["theory/ddpm.md", "theory/other.md"],
      codePaths: ["code/ddpm.py", "code/unused.py"],
    },
    global: { stubs: { teleport: true } },
  });
}

describe("AlignmentOverview", () => {
  it("lists documents and their regions with counts", () => {
    const wrapper = mountOverview();
    const text = wrapper.text();
    expect(text).toContain("对齐总览");
    expect(text).toContain("2 个文档 · 1 个区域 · 0 条关联");
    expect(text).toContain("theory/ddpm.md");
    expect(text).toContain("训练目标");
    expect(text).toContain("未绑定");
    expect(text).toContain("尚无区域");
  });

  it("switches to the code tab and opens a file", async () => {
    const wrapper = mountOverview();
    await wrapper.findAll(".overview-tab")[1].trigger("click");
    const text = wrapper.text();
    expect(text).toContain("2 个代码文件");
    expect(text).toContain("2 个未关联");
    expect(text).toContain("code/unused.py");
    await wrapper.find(".overview-code-row").trigger("click");
    expect(wrapper.emitted("select-code")?.[0]).toEqual([
      { path: "code/ddpm.py", line: null },
    ]);
  });

  it("lists muted and loose links in the review tab", async () => {
    const reviewFile: TheoryLinksFile = {
      ...file,
      links: [
        {
          id: "lnk_muted",
          regionId: "reg_train",
          role: "implements",
          theory: { path: "theory/ddpm.md", heading: [], quote: quote("被忽略的段落") },
          code: {
            path: "code/a.py",
            symbol: null,
            language: "python",
            start: 3,
            end: 4,
            snippet: "",
            hash: "sha256:1",
          },
          note: "",
          source: "user",
          review: "confirmed",
          muted: true,
          createdAt: "",
          updatedAt: "",
        },
        {
          id: "lnk_loose",
          regionId: null,
          role: "implements",
          theory: { path: "theory/ddpm.md", heading: [], quote: quote("没有区域的段落") },
          code: {
            path: "code/b.py",
            symbol: null,
            language: "python",
            start: 7,
            end: 8,
            snippet: "",
            hash: "sha256:2",
          },
          note: "",
          source: "user",
          review: "confirmed",
          muted: false,
          createdAt: "",
          updatedAt: "",
        },
      ],
    };
    const wrapper = mount(AlignmentOverview, {
      props: { file: reviewFile, paths: ["theory/ddpm.md"] },
      global: { stubs: { teleport: true } },
    });
    const tabs = wrapper.findAll(".overview-tab");
    await tabs[2].trigger("click");
    expect(wrapper.findAll(".overview-review-row")).toHaveLength(2);
    expect(wrapper.text()).toContain("已忽略");
    expect(wrapper.text()).toContain("未归入区域");
    await wrapper.findAll(".overview-review-row")[0].trigger("click");
    expect(wrapper.emitted("select")?.[0]).toEqual([
      { path: "theory/ddpm.md", regionId: "reg_train" },
    ]);
  });

  it("emits the document and region to open", async () => {
    const wrapper = mountOverview();
    await wrapper.find(".overview-region").trigger("click");
    expect(wrapper.emitted("select")?.[0]).toEqual([
      { path: "theory/ddpm.md", regionId: "reg_train" },
    ]);
    await wrapper.findAll(".overview-doc-head")[1].trigger("click");
    expect(wrapper.emitted("select")?.[1]).toEqual([
      { path: "theory/other.md", regionId: null },
    ]);
  });

  it("opens association actions from the review row context menu", async () => {
    const wrapper = mountReview();
    await wrapper.findAll(".overview-tab")[2].trigger("click");
    const row = wrapper.findAll(".overview-review-item")[0];
    await openContextMenu(row.element as HTMLElement);
    expect(labels()).toEqual(["打开代码", "打开复核", "恢复提醒", "删除"]);

    itemByLabel("打开代码").click();
    await settle();
    expect(wrapper.emitted("select-code")?.[0]).toEqual([
      { path: "code/a.py", line: 3 },
    ]);

    await openContextMenu(row.element as HTMLElement);
    itemByLabel("打开复核").click();
    await settle();
    expect(wrapper.emitted("review")?.[0]).toEqual([
      { path: "theory/ddpm.md", linkId: "lnk_muted" },
    ]);

    await openContextMenu(row.element as HTMLElement);
    itemByLabel("恢复提醒").click();
    await settle();
    expect(wrapper.emitted("toggle")?.[0]).toEqual(["lnk_muted"]);
  });

  it("keeps the existing two-step delete for a loose association", async () => {
    const wrapper = mountReview();
    await wrapper.findAll(".overview-tab")[2].trigger("click");
    const row = wrapper.findAll(".overview-review-item")[1];
    await openContextMenu(row.element as HTMLElement);
    itemByLabel("删除").click();
    await settle();
    expect(wrapper.emitted("remove")).toBeUndefined();
    const currentRow = wrapper.findAll(".overview-review-item")[1];
    expect(currentRow.text()).toContain("确认删除");

    await currentRow.get(".overview-review-action.is-danger").trigger("click");
    expect(wrapper.emitted("remove")?.[0]).toEqual(["lnk_loose"]);
  });

  it("opens a row menu with Shift+F10 and restores row focus on Escape", async () => {
    const wrapper = mountReview();
    await wrapper.findAll(".overview-tab")[2].trigger("click");
    const row = wrapper.findAll(".overview-review-row")[0].element as HTMLElement;
    row.focus();
    expect(document.activeElement).toBe(row);
    row.dispatchEvent(new KeyboardEvent("keydown", {
      key: "F10",
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    }));
    await settle();
    expect(labels()).toEqual(["打开代码", "打开复核", "恢复提醒", "删除"]);
    const menu = document.querySelector<HTMLElement>('[role="menu"]')!;
    menu.dispatchEvent(new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    }));
    await settle();
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(wrapper.findAll(".overview-review-row")[0].element);
  });

  it("closes on Escape and on the backdrop", async () => {
    const wrapper = mountOverview();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await wrapper.vm.$nextTick();
    await wrapper.find(".overview-backdrop").trigger("mousedown");
    expect(wrapper.emitted("close")).toHaveLength(2);
  });
});
