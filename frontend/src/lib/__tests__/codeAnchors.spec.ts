import { describe, expect, it } from "vitest";
import { resolveCodeRange } from "../codeAnchors";

const code = {
  start: 3,
  end: 4,
  snippet: "def forward(self, x):\n    return self.net(x)",
};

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

  it("returns the stored range when the file is shorter than it", () => {
    expect(resolveCodeRange("x = 1", code)).toEqual({
      start: 1,
      end: 1,
      status: "stale",
    });
  });
});
