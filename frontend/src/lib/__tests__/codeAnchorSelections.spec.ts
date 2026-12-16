import { describe, expect, it } from "vitest";
import { codeAnchorFromSelection, resolveCodeRange } from "../codeAnchors";

// Focused on the two APIs that existed before selection columns: this file runs
// against the 0.0.65 implementation to record a red result that fails on the
// anchor and status, not on a missing export.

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

describe("code anchors from a selection", () => {
  it.each(["", "\n"])("stores three selected lines with boundary terminator %j (#17)", async terminator => {
    const raw = selection(21, 1, 24, 1);
    const anchor = await codeAnchorFromSelection({ ...raw, text: raw.text.slice(0, -1) + terminator });
    expect(anchor).toMatchObject({ start: 21, end: 23 });
    expect(anchor).toMatchObject({ startColumn: 1, endColumn: 1 });
    expect(anchor.snippet.split("\n")).toHaveLength(3);
    expect(resolveCodeRange(content, anchor)).toEqual({ start: 21, end: 23, status: "exact" });
  });

  it("keeps a one-line Shift+Down selection exact", async () => {
    const anchor = await codeAnchorFromSelection(selection(21, 1, 22, 1));
    expect(anchor).toMatchObject({ start: 21, end: 21, startColumn: 1, endColumn: 1, snippet: source[20] });
    expect(resolveCodeRange(content, anchor)).toEqual({ start: 21, end: 21, status: "exact" });
  });

  it.each(["\n", "\r\n"])("keeps a selected blank last line with %j line endings", async eol => {
    // Monaco's 1:1–3:1 range contains the newline after line 1 and the one after blank line 2.
    const text = ["line 1", "", ""].join(eol);
    const anchor = await codeAnchorFromSelection({ path: "code/a.py", startLine: 1, startColumn: 1, endLine: 3, endColumn: 1, text });
    expect(anchor).toMatchObject({ start: 1, end: 2, startColumn: 1, endColumn: 1, snippet: "line 1\n" });
    expect(resolveCodeRange(text + "line 3", anchor)).toEqual({ start: 1, end: 2, status: "exact" });
  });

  it("resolves a selection ending part way through its last line (#23)", async () => {
    const anchor = await codeAnchorFromSelection(selection(211, 1, 214, 20));
    expect(resolveCodeRange(content, anchor)).toEqual({ start: 211, end: 214, status: "exact" });
    expect(anchor).toMatchObject({ start: 211, end: 214, startColumn: 1, endColumn: 20 });
    expect(anchor.snippet.split("\n")).toHaveLength(4);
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
});

describe("horizontal layout edits", () => {
  const code = { path:"code/draw.py", start:1, end:2, snippet:"def f(t):\n    return t + 1" };
  it("relocates a unique Python block across spacing and line shifts",()=>{
    expect(resolveCodeRange("\n\ndef f( t ):\n    return t+1",code)).toEqual({start:3,end:4,status:"moved"});
    expect(resolveCodeRange("def f(t):\n    return t+1",code).status).toBe("moved");
  });
  it("does not collapse indentation, split names, literals or operators",()=>{
    for(const body of ["  return t+1","    return t+2","    returnt + 1","    return t ** 1"]) {
      expect(resolveCodeRange("def f(t):\n"+body,code).status).toBe("stale");
    }
    const literal = { ...code, end:1, snippet:"x = 'a b'" };
    expect(resolveCodeRange("x='ab'",literal).status).toBe("stale");
    expect(resolveCodeRange("x='a b'",literal).status).toBe("moved");
  });
  it("keeps arbitrary text and ambiguous locations unresolved",()=>{
    const formatted = "def f(t):\n    return t+1";
    expect(resolveCodeRange(formatted+"\n"+formatted,code).status).toBe("stale");
    expect(resolveCodeRange(formatted,{...code,path:"description.txt"}).status).toBe("stale");
  });
});

describe("relocating a precise block", () => {
  const name = { start: 1, end: 1, startColumn: 5, endColumn: 14, snippet: "normal_kl", symbol: "normal_kl" };
  it("moves the columns as well as the line when a prefix is inserted", () => {
    expect(resolveCodeRange("async def normal_kl(x):", name)).toEqual({
      status: "moved", start: 1, end: 1, startColumn: 11, endColumn: 20,
    });
    expect(resolveCodeRange("# other\r\nasync def normal_kl(x):", name)).toEqual({
      status: "moved", start: 2, end: 2, startColumn: 11, endColumn: 20,
    });
  });
  it("does not turn a renamed variable into a match inside a longer identifier", () => {
    expect(resolveCodeRange("async def normal_kl2(x):", name).status).toBe("stale");
    expect(resolveCodeRange("def normal_kl2(x):", name).status).toBe("stale");
    expect(resolveCodeRange("def normal_kl2(x):", { ...name, symbol: null }).status).toBe("exact");
    expect(resolveCodeRange("async def prev_normal_kl(x):", name).status).toBe("stale");
    expect(resolveCodeRange("αmean1 = 2", { ...name, snippet: "mean1", symbol: "mean1", endColumn: 10 }).status).toBe("stale");
  });
  it("counts UTF-16 columns for the editor and ignores non-matches inside longer names", () => {
    expect(resolveCodeRange("🪶a = normal_kl(); old_normal_kl()", name)).toMatchObject({
      status: "moved", startColumn: 7, endColumn: 16,
    });
  });
  it("leaves two equally plausible occurrences unresolved", () => {
    expect(resolveCodeRange("f(normal_kl, normal_kl)", name).status).toBe("stale");
  });
});

describe("legacy anchors without columns", () => {
  it("resolves a unique snippet match on its stored lines as exact, not moved", () => {
    const legacy = {
      start: 211,
      end: 214,
      snippet: [...source.slice(210, 213), source[213].slice(0, 19)].join("\n"),
    };
    expect(resolveCodeRange(content, legacy)).toEqual({ start: 211, end: 214, status: "exact" });
  });

  it("reads a stored end one line past the snippet as exact with the matched range", () => {
    // Written by Heron before #17 was fixed: `end` counted the next line.
    const legacy = { start: 211, end: 215, snippet: source.slice(210, 214).join("\n") };
    expect(resolveCodeRange(content, legacy)).toEqual({ start: 211, end: 214, status: "exact" });
  });

  it.each(["", "\n", "\r\n"])("stores the same lines with legacy terminator %j", async terminator => {
    const text = source.slice(210, 214).join("\n");
    const anchor = await codeAnchorFromSelection({ path: "code/ddpm.py", startLine: 211, endLine: 214, text: text + terminator });
    expect(anchor).toMatchObject({ start: 211, end: 214, startColumn: null, endColumn: null, snippet: text });
    expect(resolveCodeRange(content, anchor)).toEqual({ start: 211, end: 214, status: "exact" });
  });

  it("preserves a blank last line before the legacy terminator", async () => {
    const anchor = await codeAnchorFromSelection({ path: "code/a.py", startLine: 1, endLine: 2, text: "line 1\n\n" });
    expect(anchor).toMatchObject({ start: 1, end: 2, snippet: "line 1\n" });
  });
});
