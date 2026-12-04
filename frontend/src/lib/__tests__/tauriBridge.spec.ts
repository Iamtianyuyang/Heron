import { describe, expect, it } from "vitest";
import { theoryLinksBinding, theoryLinksView } from "../tauriBridge";
import type { TheoryLinksFile } from "../types";

const quote = { text: "noise prediction", prefix: "", suffix: "", ordinal: 1, hash: `sha256:${"a".repeat(64)}` };

function file(code: TheoryLinksFile["links"][number]["code"]): TheoryLinksFile {
  return {
    schema: 2,
    regions: [],
    evidence: [],
    links: [{
      id: "lnk_one",
      regionId: null,
      role: "implements",
      theory: { path: "theory/ddpm.md", heading: [], quote },
      code,
      note: "",
      source: "user",
      review: "confirmed",
      muted: false,
      createdAt: "",
      updatedAt: "",
    }],
  };
}

const range = { path: "code/ddpm.py", symbol: null, language: "python", hash: `sha256:${"b".repeat(64)}` };

describe("theory link bridge mapping", () => {
  it("writes 1-based selection columns into the saved anchor", () => {
    const payload = theoryLinksBinding(file({ ...range, start: 211, end: 214, startColumn: 1, endColumn: 20, snippet: "a\nb\nc\nd" }));
    expect(payload.links![0].code).toMatchObject({ start: 211, end: 214, start_column: 1, end_column: 20 });
  });

  it("omits columns for anchors created before they were stored", () => {
    const payload = theoryLinksBinding(file({ ...range, start: 21, end: 23, snippet: "a\nb\nc" }));
    expect(payload.links![0].code.start_column).toBeUndefined();
    expect(payload.links![0].code.end_column).toBeUndefined();
  });

  it("reads columns and keeps legacy anchors without them", () => {
    const loaded = file({ ...range, start: 211, end: 214, snippet: "a\nb\nc\nd" });
    const view = theoryLinksView({
      path: "theory/links.yaml",
      exists: true,
      hash: "hash",
      file: {
        ...loaded,
        links: [
          { ...loaded.links[0], code: { ...loaded.links[0].code, start_column: 1, end_column: 20 } },
          { ...loaded.links[0], id: "lnk_two", code: { ...loaded.links[0].code, start: 21, end: 23 } },
        ],
      },
    } as unknown as Parameters<typeof theoryLinksView>[0]);
    expect(view.file.links[0].code).toMatchObject({ startColumn: 1, endColumn: 20 });
    expect(view.file.links[1].code).toMatchObject({ startColumn: null, endColumn: null });
  });
});
