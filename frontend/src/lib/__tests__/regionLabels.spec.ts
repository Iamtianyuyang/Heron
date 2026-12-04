import { expect, it } from "vitest";
import { defaultRegionLabel, labelByteLength, REGION_LABEL_MAX_BYTES } from "../regionLabels";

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
