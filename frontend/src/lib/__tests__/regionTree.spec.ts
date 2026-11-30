import { describe, expect, it } from "vitest";
import { descendantIds, regionEntries } from "../regionTree";
import type { TheoryRegion } from "../types";

function region(id: string, parentId: string | null = null): TheoryRegion {
  return {
    id,
    parentId,
    theory: {
      path: "theory/ddpm.md",
      heading: [],
      start: { text: id, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" },
      end: { text: id, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" },
    },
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

describe("regionEntries", () => {
  it("puts parents before children and tracks depth", () => {
    const entries = regionEntries([
      region("a"),
      region("b", "a"),
      region("c", "b"),
      region("d"),
    ]);
    expect(entries.map((entry) => [entry.region.id, entry.depth])).toEqual([
      ["a", 0],
      ["b", 1],
      ["c", 2],
      ["d", 0],
    ]);
  });

  it("treats missing parents as roots and avoids duplicates", () => {
    const entries = regionEntries([region("a", "missing"), region("b", "a")]);
    expect(entries.map((entry) => entry.region.id)).toEqual(["a", "b"]);
  });

  it("lists descendants for the parent picker", () => {
    const regions = [region("a"), region("b", "a"), region("c", "b"), region("d")];
    expect([...descendantIds(regions, "a")]).toEqual(["b", "c"]);
    expect([...descendantIds(regions, "d")]).toEqual([]);
  });
});
