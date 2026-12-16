import { describe, expect, it } from "vitest";
import { fencedCode, moveCaret, resolveExcerpt } from "../writingLocation";

describe("writing excerpts", () => {
  it("navigates a non-editable source across empty lines without editing the file", () => {
    const text = "import\n\nreturn α\ncall()\n";
    const home = moveCaret(text, text.length, text.length, "Home", false, true)!;
    expect(home).toEqual({ anchor: 0, focus: 0 });
    const next = moveCaret(text, home.anchor, home.focus, "ArrowDown")!;
    expect(next.focus).toBe(7);
    const row = moveCaret(text, next.anchor, next.focus, "ArrowDown")!;
    const selection = moveCaret(text, row.anchor, row.focus, "End", true)!;
    expect(text.slice(selection.anchor, selection.focus)).toBe("return α");
    const backwards = moveCaret(text, selection.anchor, selection.focus, "ArrowUp", true)!;
    expect(backwards).toEqual({ anchor: 8, focus: 7 });
    expect(moveCaret(text, 7, 4, "ArrowRight")?.focus).toBe(7);
    expect(moveCaret(text, 0, 0, "End", false, true)?.focus).toBe(text.length);
    expect(moveCaret(text, 0, 0, "c", false, true)).toBeUndefined();
  });
  it("keeps symbol columns and multi-line boundaries when quoting a link",()=>{
    const link={path:"code/a.py",snippet:"σ",symbol:null,language:null,hash:"",start:1,end:1,startColumn:5,endColumn:6};
    expect(resolveExcerpt("x = σ + b",undefined,link)).toEqual({start:4,end:5});
    const multi={...link,snippet:"σ\n + b",end:2,endColumn:5};
    expect(resolveExcerpt("x = σ\r\n + b - 1",undefined,multi)).toEqual({start:4,end:10});
  });
  it("does not split surrogate pairs", () => {
    const text="🌱\n🌿";
    expect(moveCaret(text,0,0,"ArrowRight")?.focus).toBe(2);
    expect(moveCaret(text,2,2,"ArrowLeft")?.focus).toBe(0);
    expect(moveCaret("x\n🌱",1,1,"ArrowDown")?.focus).toBe(2);
  });
  it("relocates unique excerpts on normalized text and never guesses after a duplicate", () => {
    const excerpt = { kind: "code" as const, start: 2, end: 5, value: "abc" };
    expect(resolveExcerpt("0\r\nabc",excerpt)).toEqual({start:2,end:5});
    expect(resolveExcerpt("1234\r\nabc",excerpt)).toEqual({start:5,end:8});
    expect(resolveExcerpt("1234\r\nabc abc",excerpt)).toBeUndefined();
    expect(resolveExcerpt("xyz",excerpt)).toBeUndefined();
    expect(fencedCode("~~~\n~~~")).toBe("~~~~\n~~~\n~~~\n~~~~");
  });
});
