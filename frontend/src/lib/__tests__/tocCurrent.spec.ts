import { describe, expect, it } from "vitest";
import { currentHeadingId } from "../tocCurrent";

const entries = [
  { id: "intro", top: 0 },
  { id: "method", top: 400 },
  { id: "results", top: 900 },
];

describe("currentHeadingId", () => {
  it("returns the last heading that reached the reading line", () => {
    expect(currentHeadingId(entries, -10)).toBeNull();
    expect(currentHeadingId(entries, 0)).toBe("intro");
    expect(currentHeadingId(entries, 700)).toBe("method");
    expect(currentHeadingId(entries, 5000)).toBe("results");
  });

  it("handles documents without headings", () => {
    expect(currentHeadingId([], 100)).toBeNull();
  });
});
