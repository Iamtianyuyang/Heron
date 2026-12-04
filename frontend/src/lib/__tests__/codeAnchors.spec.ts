import { describe, expect, it } from "vitest";
import { resolveCodeFile, resolveCodeRange } from "../codeAnchors";
import type { CodeAnchor } from "../types";

const code = {
  start: 3,
  end: 4,
  snippet: "def forward(self, x):\n    return self.net(x)",
};

describe("resolveCodeFile", () => {
  const anchor = { ...code, path: "code/a.py" } as CodeAnchor;
  it("distinguishes missing files from unreadable files and incomplete trees", async () => {
    const read = async () => { throw new Error("permission denied"); };
    expect(await resolveCodeFile(anchor, read, { truncated: false, entries: [] })).toEqual({ status: "missing" });
    expect(await resolveCodeFile(anchor, read, { truncated: true, entries: [] })).toEqual({ status: "unavailable" });
    expect(await resolveCodeFile(anchor, read, { truncated: false, entries: [{ kind: "file", path: anchor.path }] })).toEqual({ status: "unavailable" });
  });
});

describe("resolveCodeRange", () => {
  it("keeps the stored range when the text matches", () => {
    const content = "import torch\n\n" + code.snippet + "\n\nmodel = Model()";
    expect(resolveCodeRange(content, code)).toEqual({
      start: 3,
      end: 4,
      status: "exact",
    });
  });

  it("finds a moved snippet after lines are inserted above", () => {
    const content = "import torch\n# added\n# added\n\n" + code.snippet + "\n";
    expect(resolveCodeRange(content, code)).toEqual({
      start: 5,
      end: 6,
      status: "moved",
    });
  });

  it("tolerates CRLF files", () => {
    const content = ("import torch\n\n" + code.snippet + "\n").replace(/\n/g, "\r\n");
    expect(resolveCodeRange(content, code).status).toBe("exact");
  });

  it("reports stale when the snippet is gone", () => {
    expect(resolveCodeRange("def other():\n    pass\n", code).status).toBe("stale");
  });

  it("reports stale instead of guessing when the snippet is ambiguous", () => {
    const content = `import torch\n\n${code.snippet}\n\n${code.snippet}\n`;
    expect(resolveCodeRange(content, { ...code, start: 10, end: 11 }).status).toBe("stale");
  });

  it("does not treat a clamped out-of-bounds range as exact", () => {
    expect(resolveCodeRange("one\ntarget", { start: 9, end: 9, snippet: "target" }).status).toBe("moved");
  });

  it("returns the stored range when the file is shorter than it", () => {
    expect(resolveCodeRange("x = 1", code)).toEqual({
      start: 1,
      end: 1,
      status: "stale",
    });
  });
});
