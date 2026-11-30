import { describe, expect, it } from "vitest";
import { buildAlignmentMarkdown } from "../alignmentExport";
import type { TheoryLinksFile } from "../types";

function anchor(text: string) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
}

const file: TheoryLinksFile = {
  schema: 1,
  regions: [
    {
      id: "reg_train",
      parentId: null,
      theory: { path: "theory/ddpm.md", heading: [], start: anchor("训练目标"), end: anchor("Adam。") },
      kind: "objective",
      label: "训练目标",
      summary: "噪声预测损失。",
      source: "user",
      review: "confirmed",
      muted: false,
      color: 1,
      createdAt: "",
      updatedAt: "",
    },
    {
      id: "reg_free",
      parentId: null,
      theory: { path: "theory/ddpm.md", heading: [], start: anchor("采样"), end: anchor("结束") },
      kind: "algorithm",
      label: "采样",
      summary: "",
      source: "user",
      review: "confirmed",
      muted: false,
      color: null,
      createdAt: "",
      updatedAt: "",
    },
    {
      id: "reg_other",
      parentId: null,
      theory: { path: "theory/other.md", heading: [], start: anchor("别处"), end: anchor("别处") },
      kind: "other",
      label: "别的文档",
      summary: "",
      source: "user",
      review: "confirmed",
      muted: false,
      color: null,
      createdAt: "",
      updatedAt: "",
    },
  ],
  links: [
    {
      id: "lnk_1",
      regionId: "reg_train",
      role: "implements",
      theory: {
        path: "theory/ddpm.md",
        heading: [],
        quote: anchor("训练目标"),
      },
      code: {
        path: "code/ddpm.py",
        symbol: null,
        language: "python",
        start: 44,
        end: 51,
        snippet: "",
        hash: "sha256:1",
      },
      note: "MSE loss",
      source: "user",
      review: "confirmed",
      muted: false,
      createdAt: "",
      updatedAt: "",
    },
    {
      id: "lnk_2",
      regionId: "reg_train",
      role: "validates",
      theory: {
        path: "theory/ddpm.md",
        heading: [],
        quote: anchor("训练目标"),
      },
      code: {
        path: "code/tests/test_ddpm.py",
        symbol: null,
        language: "python",
        start: 40,
        end: 43,
        snippet: "",
        hash: "sha256:2",
      },
      note: "",
      source: "agent",
      review: "confirmed",
      muted: false,
      createdAt: "",
      updatedAt: "",
    },
    {
      id: "lnk_muted",
      regionId: "reg_train",
      role: "implements",
      theory: {
        path: "theory/ddpm.md",
        heading: [],
        quote: anchor("训练目标"),
      },
      code: {
        path: "code/old.py",
        symbol: null,
        language: "python",
        start: 1,
        end: 2,
        snippet: "",
        hash: "sha256:3",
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
      role: "reference",
      theory: {
        path: "theory/ddpm.md",
        heading: [],
        quote: anchor("一段没有区域的引文"),
      },
      code: {
        path: "code/extra.py",
        symbol: null,
        language: "python",
        start: 5,
        end: 6,
        snippet: "",
        hash: "sha256:4",
      },
      note: "",
      source: "user",
      review: "confirmed",
      muted: false,
      createdAt: "",
      updatedAt: "",
    },
  ],
  evidence: [
    {
      id: "ev_loss",
      linkId: "lnk_1",
      regionId: null,
      path: "experiments/artifacts/loss.png",
      note: "",
      createdAt: "",
    },
    {
      id: "ev_region",
      linkId: null,
      regionId: "reg_free",
      path: "data/samples.npz",
      note: "",
      createdAt: "",
    },
  ],
};

describe("buildAlignmentMarkdown", () => {
  it("lists regions, their code links, roles, and notes", () => {
    const text = buildAlignmentMarkdown(file, "theory/ddpm.md");
    expect(text).toContain("# 对齐摘要：theory/ddpm.md");
    expect(text).toContain("## 训练目标");
    expect(text).toContain("噪声预测损失。");
    expect(text).toContain("- `code/ddpm.py` L44–L51 · 实现");
    expect(text).toContain("  - MSE loss");
    expect(text).toContain("- `code/tests/test_ddpm.py` L40–L43 · 验证");
    expect(text).toContain("  - 证据：`experiments/artifacts/loss.png`");
    expect(text).not.toContain("code/old.py");
    expect(text).not.toContain("别的文档");
  });

  it("marks unbound regions and lists links without a region", () => {
    const text = buildAlignmentMarkdown(file, "theory/ddpm.md");
    expect(text).toContain("## 采样");
    expect(text).toContain("- 未绑定代码");
    expect(text).toContain("- 证据：`data/samples.npz`");
    expect(text).toContain("## 未归入区域的关联");
    expect(text).toContain("一段没有区域的引文 → `code/extra.py` L5–L6 · 参考");
  });

  it("exports moved positions and labels unresolved stored locations", () => {
    const text = buildAlignmentMarkdown(file, "theory/ddpm.md", {
      lnk_1: { status: "moved", start: 47, end: 54 },
      lnk_2: { status: "stale", start: 40, end: 43 },
      lnk_loose: { status: "unavailable" },
    });
    expect(text).toContain("`code/ddpm.py` L47–L54（已移动）");
    expect(text).toContain("`code/tests/test_ddpm.py` 原 L40–L43（片段失效或有歧义，未定位）");
    expect(text).toContain("`code/extra.py` 原 L5–L6（无法读取，未定位）");
  });

  it("handles a document without regions or links", () => {
    expect(buildAlignmentMarkdown(file, "theory/empty.md")).toBe(
      "# 对齐摘要：theory/empty.md\n\n（尚无区域或关联）\n",
    );
  });
});
