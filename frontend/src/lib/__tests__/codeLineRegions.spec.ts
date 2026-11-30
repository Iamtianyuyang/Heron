import { describe, expect, it } from "vitest";
import { regionsOnLine, type RegionMark } from "../codeLineRegions";

const alpha = { id: "a", label: "Alpha", path: "theory/a.md", tone: 1 };
const beta = { id: "b", label: "Beta", path: "theory/a.md", tone: 2 };
const marks: RegionMark[] = [
  { start: 10, end: 20, region: alpha },
  { start: 15, end: 25, region: beta },
  { start: 10, end: 20, region: alpha },
  { start: 30, end: 31, region: null },
];

describe("regionsOnLine", () => {
  it("returns distinct covering regions in link order", () => {
    expect(regionsOnLine(marks, 16).map((region) => region.id)).toEqual(["a", "b"]);
    expect(regionsOnLine(marks, 21).map((region) => region.id)).toEqual(["b"]);
  });

  it("ignores uncovered lines and loose links", () => {
    expect(regionsOnLine(marks, 5)).toEqual([]);
    expect(regionsOnLine(marks, 30)).toEqual([]);
  });
});
