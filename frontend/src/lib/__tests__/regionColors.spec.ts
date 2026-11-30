import { describe, expect, it } from "vitest";
import { regionTone } from "../regionColors";

describe("regionTone", () => {
  it("uses the stored tone when it is a valid palette index", () => {
    expect(regionTone("reg_anything", 3)).toBe(3);
    expect(regionTone("reg_anything", 0)).toBe(0);
  });

  it("falls back to a stable id hash for missing or invalid tones", () => {
    const expected = regionTone("reg_stable");
    expect(regionTone("reg_stable", null)).toBe(expected);
    expect(regionTone("reg_stable", 9)).toBe(expected);
    expect(regionTone("reg_stable", 1.5)).toBe(expected);
    expect(regionTone("reg_stable")).toBe(expected);
  });
});
