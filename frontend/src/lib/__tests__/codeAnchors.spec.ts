import { describe, expect, it } from "vitest";
import { codeAnchorFromSelection, normalizeCodeSelection, resolveCodeFile, resolveCodeRange } from "../codeAnchors";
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

// Issues #17/#23: a selection that ends at the next line's column 1, or part
// way through its last line, must resolve to its own stored range.
const source = Array.from({ length: 216 }, (_, index) => `value_${index + 1} = ${index + 1}`);
source[20] = "    def validate(self) -> None:";
source[21] = "        self.n_samples = 800";
source[22] = "        return None";
source[210] = "    def sample_ddpm(self):";
source[211] = "        for index in range(self.timesteps):";
source[212] = "            x0 = np.clip(x0, -8.0, 8.0)";
source[213] = "            math.sqrt(abar_previous) * beta / one_minus_abar * x0";
const content = source.join("\n");

function selection(startLine: number, startColumn: number, endLine: number, endColumn: number) {
  const all = content.split("\n");
  const head = all[startLine - 1].slice(startColumn - 1);
  const middle = all.slice(startLine, endLine - 1);
  const tail = all[endLine - 1].slice(0, endColumn - 1);
  return {
    path: "code/ddpm.py",
    startLine, startColumn, endLine, endColumn,
    text: [head, ...middle, tail].join("\n"),
  };
}

describe("normalizeCodeSelection", () => {
  it("ends a line selection on its last full line instead of the next line", () => {
    const normalized = normalizeCodeSelection(selection(21, 1, 24, 1));
    expect(normalized).toMatchObject({ startLine: 21, endLine: 23, endColumn: 1 });
    expect(normalized.text.split("\n")).toHaveLength(3);
  });

  it("keeps a deliberately selected blank last line", () => {
    const blank = { path: "code/a.py", startLine: 1, startColumn: 1, endLine: 3, endColumn: 1, text: "line 21\n" };
    const normalized = normalizeCodeSelection(blank);
    expect(normalized).toMatchObject({ startLine: 1, endLine: 2, endColumn: 1 });
    expect(normalized.text).toBe("line 21\n");
    const anchor = { start: 1, end: normalized.endLine, startColumn: 1, endColumn: 1, snippet: normalized.text };
    expect(resolveCodeRange(blank.text, anchor)).toEqual({ start: 1, end: 2, status: "exact" });
  });
});

describe("code anchors with selection columns", () => {
  it.each([true, false])("stores a line selection ending at the next line's column 1 (trailing newline: %s)", async trailing => {
    const raw = selection(21, 1, 24, 1);
    const anchor = await codeAnchorFromSelection({ ...raw, text: trailing ? `${raw.text}\n` : raw.text });
    expect(anchor).toMatchObject({ start: 21, end: 23, startColumn: 1, endColumn: 1 });
    expect(anchor.snippet.split("\n")).toHaveLength(3);
    expect(resolveCodeRange(content, anchor)).toEqual({ start: 21, end: 23, status: "exact" });
  });

  it("resolves a selection ending part way through its last line", async () => {
    const anchor = await codeAnchorFromSelection(selection(211, 1, 214, 20));
    expect(anchor).toMatchObject({ start: 211, end: 214, startColumn: 1, endColumn: 20 });
    expect(anchor.snippet.split("\n")).toHaveLength(4);
    expect(resolveCodeRange(content, anchor)).toEqual({ start: 211, end: 214, status: "exact" });
  });

  it("resolves a selection ending at the end of its last line", async () => {
    const anchor = await codeAnchorFromSelection(selection(211, 1, 214, source[213].length + 1));
    expect(anchor).toMatchObject({ start: 211, end: 214, endColumn: source[213].length + 1 });
    expect(resolveCodeRange(content, anchor).status).toBe("exact");
  });

  it("keeps a selection that starts part way through a line", async () => {
    const anchor = await codeAnchorFromSelection(selection(212, 13, 214, 20));
    expect(anchor).toMatchObject({ start: 212, end: 214, startColumn: 13 });
    expect(resolveCodeRange(content, anchor)).toEqual({ start: 212, end: 214, status: "exact" });
  });

  it("tolerates CRLF files and CRLF snippets", async () => {
    const anchor = await codeAnchorFromSelection(selection(211, 1, 214, 20));
    const crlf = content.replace(/\n/g, "\r\n");
    expect(resolveCodeRange(crlf, anchor)).toEqual({ start: 211, end: 214, status: "exact" });
    const crlfAnchor = await codeAnchorFromSelection({ ...selection(211, 1, 214, 20), text: selection(211, 1, 214, 20).text.replace(/\n/g, "\r\n") });
    expect(resolveCodeRange(content, crlfAnchor)).toEqual({ start: 211, end: 214, status: "exact" });
  });

  it("reports a real shift as moved", async () => {
    const anchor = await codeAnchorFromSelection(selection(211, 1, 214, 20));
    const shifted = ["# inserted", ...content.split("\n")].join("\n");
    expect(resolveCodeRange(shifted, anchor)).toEqual({ start: 212, end: 215, status: "moved" });
  });

  it("reports a repeated snippet as stale", async () => {
    const anchor = await codeAnchorFromSelection(selection(211, 1, 214, 20));
    const duplicated = `# inserted\n${content}\n${anchor.snippet}`;
    expect(resolveCodeRange(duplicated, anchor).status).toBe("stale");
  });

  it("does not report a legacy anchor without columns as moved at the same lines", () => {
    const legacy = { start: 3, end: 4, snippet: code.snippet };
    expect(resolveCodeRange(content.replace(source[2], code.snippet.split("\n")[0]), legacy).status).toBe("stale");
    const legacyContent = ["a", "b", code.snippet, "c"].join("\n");
    expect(resolveCodeRange(legacyContent, legacy)).toEqual({ start: 3, end: 4, status: "exact" });
  });

  it("reads a legacy anchor whose stored end is one line past its snippet as exact", () => {
    // Written by Heron before #17 was fixed: `end` counted the line after the selection.
    const legacy = { start: 211, end: 215, snippet: source.slice(210, 214).join("\n") };
    expect(resolveCodeRange(content, legacy)).toEqual({ start: 211, end: 214, status: "exact" });
  });
});
