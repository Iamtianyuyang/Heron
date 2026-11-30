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

  it("closes on Escape and on the backdrop", async () => {
    const wrapper = mountOverview();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await wrapper.vm.$nextTick();
    await wrapper.find(".overview-backdrop").trigger("mousedown");
    expect(wrapper.emitted("close")).toHaveLength(2);
  });
});
