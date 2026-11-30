import { describe, expect, it } from "vitest";
import { reviewBuckets } from "../reviewLinks";
import type { TheoryLinksFile } from "../types";

function anchor(text: string) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
}

function link(id: string, regionId: string | null, muted = false) {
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
    muted,
    createdAt: "",
    updatedAt: "",
  };
}

const file: TheoryLinksFile = {
  schema: 2,
  regions: [
    {
      id: "reg",
      parentId: null,
      theory: { path: "theory/a.md", heading: [], start: anchor("a"), end: anchor("a") },
      kind: "other",
      label: "reg",
      summary: "",
      source: "user",
      review: "confirmed",
      muted: false,
      color: null,
      createdAt: "",
      updatedAt: "",
    },
    {
      id: "muted-region",
      parentId: null,
      theory: { path: "theory/a.md", heading: [], start: anchor("m"), end: anchor("m") },
      kind: "other",
      label: "muted-region",
      summary: "",
      source: "user",
      review: "confirmed",
      muted: true,
      color: null,
      createdAt: "",
      updatedAt: "",
    },
  ],
  links: [
    link("ok", "reg"),
    link("muted", "reg", true),
    link("loose", null),
    link("to-muted", "muted-region"),
  ],
  evidence: [],
};

describe("reviewBuckets", () => {
  it("collects muted links and links outside live regions", () => {
    const buckets = reviewBuckets(file);
    expect(buckets.muted.map((item) => item.id)).toEqual(["muted"]);
    expect(buckets.loose.map((item) => item.id)).toEqual(["loose", "to-muted"]);
  });
});
