import { expect, it } from "vitest";
import { defaultRegionLabel, labelByteLength, paperBlockLabel, REGION_LABEL_MAX_BYTES } from "../regionLabels";

it("labels only consecutive numbered steps and preserves the first row", () => {
  expect(paperBlockLabel("2: for t = T, …, 1 do", 4, ["2:for", "3:z", "4:x"]))
    .toBe("步骤 2–4 · for t = T, …, 1 do");
  expect(paperBlockLabel("2: for", 4, ["2:for", "4:x"])).toBe("2: for");
  expect(paperBlockLabel("2: for", 4, ["2:for", "else", "3:x"])).toBe("2: for");
  expect(paperBlockLabel("2: for", 4, ["2:for"])).toBe("2: for");
  expect(paperBlockLabel("Algorithm 2 Sampling", 4, ["Algo", "1:x"])).toBe("Algorithm 2 Sampling");
});

it("keeps controls out of labels and names a chart without inventing a quote", () => {
  expect(paperBlockLabel("x\u000f + y", 4, [])).toBe("x + y");
  expect(paperBlockLabel("\u000f", 4, [])).toBe("第 4 页 · 图形区域");
  expect(paperBlockLabel("𝛼".repeat(37), 1, [])).toBe("𝛼".repeat(35) + "…");
});

it("keeps a formula whole even when it exceeds 24 characters", () => {
  const formula = "q(xt∣x0)=N(αˉt x0,(1−αˉt)I)";
  expect(defaultRegionLabel(formula)).toBe(formula);
});

it("uses a semantic label for selections that exceed the UTF-8 byte limit", () => {
  const nearLimit = "汉".repeat(66) + "ab";
  expect(labelByteLength(nearLimit)).toBe(REGION_LABEL_MAX_BYTES);
  expect(defaultRegionLabel(nearLimit)).toBe(nearLimit);
  expect(defaultRegionLabel(nearLimit + "c")).toBe("原理选区");
});

it("normalizes whitespace and provides a default for empty text", () => {
  expect(defaultRegionLabel("  check   schedule\nmonotonic ")).toBe("check schedule monotonic");
  expect(defaultRegionLabel("   ")).toBe("原理选区");
});
