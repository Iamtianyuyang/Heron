import { describe, expect, it } from "vitest";
import { splitRegion } from "../regionSplit";
import type { TheoryLinksFile, TheoryRegion } from "../types";

function anchor(text: string) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
}

const region: TheoryRegion = {
  id: "reg",
  parentId: null,
  theory: { path: "theory/a.md", heading: [], start: anchor("start"), end: anchor("end") },
  kind: "definition",
  label: "训练",
  summary: "摘要",
  source: "user",
  review: "confirmed",
  muted: false,
  color: 2,
  createdAt: "",
  updatedAt: "",
};

const file: TheoryLinksFile = {
  schema: 2,
  regions: [region],
  links: [
    {
      id: "l1",
      regionId: "reg",
      role: "implements",
      theory: { path: "theory/a.md", heading: [], quote: anchor("start") },
      code: {
        path: "code/a.py",
        symbol: null,
        language: "python",
        start: 1,
        end: 2,
        snippet: "",
        hash: "sha256:1",
      },
      note: "",
      source: "user",
      review: "confirmed",
      muted: false,
      createdAt: "",
      updatedAt: "",
    },
  ],
  evidence: [],
};

describe("splitRegion", () => {
  it("keeps links on the original and adds the right half", () => {
    const result = splitRegion(file, "reg", "reg_new", "训练（续）", 3, {
      left: { start: anchor("left-start"), end: anchor("left-end") },
      right: { start: anchor("right-start"), end: anchor("right-end") },
    })!;
    expect(result.newRegionId).toBe("reg_new");
    const original = result.file.regions.find((item) => item.id === "reg")!;
    expect(original.theory.start.text).toBe("left-start");
    expect(original.theory.end.text).toBe("left-end");
    expect(original.label).toBe("训练");
    const added = result.file.regions.find((item) => item.id === "reg_new")!;
    expect(added.theory.start.text).toBe("right-start");
    expect(added.theory.end.text).toBe("right-end");
    expect(added.label).toBe("训练（续）");
    expect(added.summary).toBe("");
    expect(added.color).toBe(3);
    expect(result.file.links[0].regionId).toBe("reg");
  });

  it("returns null for a missing region", () => {
    expect(
      splitRegion(file, "missing", "x", "x", 0, {
        left: { start: anchor("a"), end: anchor("b") },
        right: { start: anchor("b"), end: anchor("c") },
      }),
    ).toBeNull();
  });
});
