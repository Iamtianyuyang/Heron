import { describe, expect, it } from "vitest";
import { mergeRegions } from "../regionMerge";
import type { TheoryLinksFile, TheoryRegion } from "../types";

function anchor(text: string) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
}

function region(id: string, path = "theory/a.md", parentId: string | null = null): TheoryRegion {
  return {
    id,
    parentId,
    theory: { path, heading: [], start: anchor(id), end: anchor(id) },
    kind: "other",
    label: id,
    summary: "",
    source: "user",
    review: "confirmed",
    muted: false,
    color: null,
    createdAt: "",
    updatedAt: "",
  };
}

function link(id: string, regionId: string) {
  return {
    id,
    regionId,
    role: "implements" as const,
    theory: { path: "theory/a.md", heading: [], quote: anchor(id) },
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
    source: "user" as const,
    review: "confirmed" as const,
    muted: false,
    createdAt: "",
    updatedAt: "",
  };
}

const file: TheoryLinksFile = {
  schema: 2,
  regions: [region("src"), region("child", "theory/a.md", "src"), region("dst")],
  links: [link("l1", "src"), link("l2", "src"), link("l3", "dst")],
  evidence: [
    { id: "e1", linkId: null, regionId: "src", path: "data/a.png", note: "", createdAt: "" },
    { id: "e2", linkId: null, regionId: "dst", path: "data/b.png", note: "", createdAt: "" },
  ],
};

describe("mergeRegions", () => {
  it("moves links, evidence, and children onto the target", () => {
    const merged = mergeRegions(file, "src", "dst", {
      start: anchor("union-start"),
      end: anchor("union-end"),
    });
    expect(merged.regions.map((item) => item.id)).toEqual(["child", "dst"]);
    const target = merged.regions.find((item) => item.id === "dst")!;
    expect(target.theory.start.text).toBe("union-start");
    expect(target.theory.end.text).toBe("union-end");
    expect(merged.regions.find((item) => item.id === "child")?.parentId).toBe("dst");
    expect(merged.links.map((item) => item.regionId)).toEqual(["dst", "dst", "dst"]);
    expect(merged.evidence?.map((item) => item.regionId)).toEqual(["dst", "dst"]);
  });

  it("leaves the file untouched for invalid pairs", () => {
    expect(mergeRegions(file, "src", "src", { start: anchor("x"), end: anchor("x") })).toBe(file);
    expect(
      mergeRegions(file, "src", "missing", { start: anchor("x"), end: anchor("x") }),
    ).toBe(file);
    const otherDoc = { ...file, regions: [...file.regions, region("other", "theory/b.md")] };
    expect(
      mergeRegions(otherDoc, "src", "other", { start: anchor("x"), end: anchor("x") }),
    ).toBe(otherDoc);
  });
});
