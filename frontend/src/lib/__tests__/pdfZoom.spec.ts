import { describe, expect, it } from "vitest";
import { clampPdfZoom } from "../pdfZoom";

describe("clampPdfZoom", () => {
  it("clamps to 50–300% and rounds to 5% steps", () => {
    expect(clampPdfZoom(1)).toBe(1);
    expect(clampPdfZoom(1.26)).toBe(1.25);
    expect(clampPdfZoom(0.2)).toBe(0.5);
    expect(clampPdfZoom(9)).toBe(3);
  });
});
