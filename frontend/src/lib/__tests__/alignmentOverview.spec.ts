import { describe, expect, it } from "vitest";
import { buildAlignmentOverview } from "../alignmentOverview";
import type { TheoryLinksFile } from "../types";

function quote(text: string) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
}

function region(id: string, path: string, muted = false) {
  return {
    id,
    parentId: null,
    theory: { path, heading: [], start: quote(id), end: quote(id) },
    kind: "other" as const,
    label: id,
    summary: "",
    source: "user" as const,
    review: "confirmed" as const,
    muted,
    color: null,
    createdAt: "",
    updatedAt: "",
  };
}

function link(id: string, regionId: string | null, path: string, muted = false) {
  return {
    id,
    regionId,
    role: "implements" as const,
    theory: { path, heading: [], quote: quote(id) },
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
    muted,
    createdAt: "",
    updatedAt: "",
  };
}

const file: TheoryLinksFile = {
  schema: 2,
  regions: [
    region("reg_train", "theory/ddpm.md"),
    region("reg_free", "theory/ddpm.md"),
    region("reg_muted", "theory/ddpm.md", true),
    region("reg_orphan", "theory/gone.md"),
  ],
  links: [
    link("lnk_train", "reg_train", "theory/ddpm.md"),
    link("lnk_loose", null, "theory/ddpm.md"),
    link("lnk_muted", "reg_train", "theory/ddpm.md", true),
    link("lnk_to_muted", "reg_muted", "theory/ddpm.md"),
  ],
  evidence: [
    {
      id: "ev_region",
      linkId: null,
      regionId: "reg_train",
      path: "experiments/a.png",
      note: "",
      createdAt: "",
    },
    {
      id: "ev_link",
      linkId: "lnk_train",
      regionId: null,
      path: "experiments/b.csv",
      note: "",
      createdAt: "",
    },
  ],
};

describe("buildAlignmentOverview", () => {
  it("groups regions and links by document in the given order", () => {
    const overview = buildAlignmentOverview(file, [
      "theory/empty.md",
      "theory/ddpm.md",
    ]);
    expect(overview.docs.map((doc) => doc.path)).toEqual([
      "theory/empty.md",
      "theory/ddpm.md",
      "theory/gone.md",
    ]);
    expect(overview.docs[0]).toMatchObject({ regions: [], unbound: 0, loose: 0 });
    const ddpm = overview.docs[1];
    expect(ddpm.regions.map((item) => item.id)).toEqual([
      "reg_train",
      "reg_free",
    ]);
    expect(ddpm.links).toBe(1);
    expect(ddpm.loose).toBe(2);
    expect(ddpm.unbound).toBe(1);
  });

  it("groups links by code file and counts uncovered files", () => {
    const overview = buildAlignmentOverview(
      file,
      ["theory/ddpm.md"],
      ["code/a.py", "code/b.py", "code/c.py"],
    );
    expect(overview.code.map((item) => item.path)).toEqual([
      "code/a.py",
      "code/b.py",
      "code/c.py",
    ]);
    expect(overview.code[0]).toMatchObject({
      links: 3,
      regions: 1,
      firstLine: 1,
    });
    expect(overview.code[1]).toMatchObject({ links: 0, regions: 0, firstLine: null });
    expect(overview).toMatchObject({ linkedCode: 1, unlinkedCode: 2 });
  });

  it("counts evidence on a region and on its links", () => {
    const ddpm = buildAlignmentOverview(file, ["theory/ddpm.md"]).docs[0];
    expect(ddpm.regions[0]).toMatchObject({ links: 1, evidence: 2 });
    expect(ddpm.regions[1]).toMatchObject({ links: 0, evidence: 0 });
  });

  it("excludes muted items and reports project totals", () => {
    const overview = buildAlignmentOverview(file, ["theory/ddpm.md"]);
    expect(overview).toMatchObject({
      regions: 3,
      unbound: 2,
      links: 3,
      loose: 2,
      evidence: 2,
    });
  });
});
