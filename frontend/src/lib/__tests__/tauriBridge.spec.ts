import { describe, expect, it } from "vitest";
import { theoryLinksBinding, theoryLinksView, toCloseState } from "../tauriBridge";
import type { TheoryLinksFile } from "../types";

const quote = { text: "noise prediction", prefix: "", suffix: "", ordinal: 1, hash: `sha256:${"a".repeat(64)}` };

function file(code: TheoryLinksFile["links"][number]["code"]): TheoryLinksFile {
  return {
    schema: 3,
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

describe("close state bridge mapping", () => {
  it("carries the persisted close error into the dialog state", () => {
    const mapped = toCloseState({
      pending: false,
      phase: null,
      message: null,
      error: "等待实验清理超时。",
    } as never);
    expect(mapped).toEqual({
      pending: false,
      phase: null,
      message: null,
      error: "等待实验清理超时。",
    });
  });

  it("maps an absent error to null", () => {
    const mapped = toCloseState({ pending: true, phase: "confirm", message: "demo", error: null } as never);
    expect(mapped.error).toBeNull();
    expect(mapped.phase).toBe("confirm");
  });
});

describe("theory link bridge mapping", () => {
  it("writes 1-based selection columns into the saved anchor", () => {
    const payload = theoryLinksBinding(file({ ...range, start: 211, end: 214, startColumn: 1, endColumn: 20, snippet: "a\nb\nc\nd" }));
    expect(payload.schema).toBe(3);
    expect(payload.links![0].code).toMatchObject({ start: 211, end: 214, start_column: 1, end_column: 20 });
  });

  it("omits columns for anchors created before they were stored", () => {
    const payload = theoryLinksBinding(file({ ...range, start: 21, end: 23, snippet: "a\nb\nc" }));
    expect(payload.links![0].code.start_column).toBeUndefined();
    expect(payload.links![0].code.end_column).toBeUndefined();
  });

  it("reads columns and keeps legacy anchors without them", () => {
    const linked = { ...range, start: 211, end: 214, startColumn: 1, endColumn: 20, snippet: "a\nb\nc\nd" };
    const legacy = { ...range, start: 21, end: 23, startColumn: null, endColumn: null, snippet: "a\nb\nc" };
    const expected = file(linked);
    expected.links.push({ ...expected.links[0], id: "lnk_two", code: legacy });
    const command = theoryLinksBinding(expected);
    // Rust serializes optional columns as omitted keys and fills the other DTO fields.
    const persisted = JSON.parse(JSON.stringify(command)) as Parameters<typeof theoryLinksView>[0]["file"];
    const view = theoryLinksView({ path: "theory/links.yaml", exists: true, hash: "hash", file: persisted, warnings: [], skipped_records: 0 });
    expect(view.file).toEqual(expected);
  });
});

  it("defaults omitted registry warnings to an empty list", () => {
    const command = theoryLinksBinding(file({ ...range, start: 1, end: 2, snippet: "a" }));
    const persisted = JSON.parse(JSON.stringify(command)) as Parameters<typeof theoryLinksView>[0]["file"];
    const view = theoryLinksView({
      path: "theory/links.yaml",
      exists: true,
      hash: "hash",
      file: persisted,
    } as unknown as Parameters<typeof theoryLinksView>[0]);
    expect(view.warnings).toEqual([]);
  });

  it("keeps tolerant-loader warnings for the panel", () => {
    const command = theoryLinksBinding(file({ ...range, start: 1, end: 2, snippet: "a" }));
    const persisted = JSON.parse(JSON.stringify(command)) as Parameters<typeof theoryLinksView>[0]["file"];
    const warnings = ["theory/links.yaml：区域 `reg_bad` 的字段 label 超过 200 字节，已跳过。"];
    const view = theoryLinksView({ path: "theory/links.yaml", exists: true, hash: "hash", file: persisted, warnings, skipped_records: 24 });
    expect(view.warnings).toEqual(warnings);
    expect(view.skippedRecords).toBe(24);
  });
