import { describe, expect, it } from "vitest";
import { isCodePath, normalizedCodeRoots } from "../codeRoots";

describe("code roots", () => {
  it("defaults to code/ when nothing is configured", () => {
    expect(normalizedCodeRoots(undefined)).toEqual(["code"]);
    expect(normalizedCodeRoots([])).toEqual(["code"]);
    expect(isCodePath("code/ddpm.py")).toBe(true);
    expect(isCodePath("src/train.py")).toBe(false);
  });

  it("matches configured roots and their subdirectories only", () => {
    const roots = ["src", "models/"];
    expect(normalizedCodeRoots(roots)).toEqual(["src", "models"]);
    expect(isCodePath("src/train.py", roots)).toBe(true);
    expect(isCodePath("src/deep/model.py", roots)).toBe(true);
    expect(isCodePath("models/score.py", roots)).toBe(true);
    expect(isCodePath("docs/notes.md", roots)).toBe(false);
    expect(isCodePath("srcs/train.py", roots)).toBe(false);
    expect(isCodePath("src", roots)).toBe(true);
  });
});
