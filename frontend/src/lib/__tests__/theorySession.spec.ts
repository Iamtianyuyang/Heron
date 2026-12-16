import { beforeEach, describe, expect, it } from "vitest";
import {
  readTheoryPath,
  readReadingPin,
  readReadingChoice,
  rememberReadingChoice,
  saveReadingPin,
  readPdfPosition,
  rememberPdfPosition,
  readTheoryScroll,
  rememberTheoryPath,
  rememberTheoryScroll,
} from "../theorySession";

beforeEach(() => {
  window.localStorage.clear();
});

describe("theory session memory", () => {
  it("keeps the last paper and implementation IDs independently of a research pin", () => {
    const last = { card: "r1", link: "loop", content: "discard this text" };
    saveReadingPin("A::p.pdf", { card: "r1", link: "step" });
    rememberReadingChoice("A", "p.pdf", "file.py", last);
    expect(readReadingChoice("A", "p.pdf", "file.py")).toEqual({ card: "r1", link: "loop" });
    expect(readReadingChoice("B", "p.pdf", "file.py")).toBeNull();
    expect(readReadingChoice("A", "v2.pdf", "file.py")).toBeNull();
    expect(readReadingChoice("A", "p.pdf", "ref/file.py")).toBeNull();
    expect(window.localStorage.getItem("heron.last-comparison:A")).not.toContain(last.content);
    rememberReadingChoice("A", "p.pdf", "file.py", { card: "unlinked" });
    expect(readReadingChoice("A", "p.pdf", "file.py")?.link).toBeUndefined();
    rememberReadingChoice("A", "p.pdf", "file.py", null);
    expect(readReadingChoice("A", "p.pdf", "file.py")).toBeNull();
    expect(readReadingPin("A::p.pdf")).toEqual({ card: "r1", link: "step" });
  });

  it("ignores damaged comparison memory", () => {
    for (const raw of ["error", "null", '{"card":"r","source":"f","paper":"p","link":{}}']) {
      window.localStorage.setItem("heron.last-comparison:A", raw);
      expect(readReadingChoice("A", "p", "f")).toBeNull();
    }
  });

  it("remembers the last document per project", () => {
    expect(readTheoryPath(null)).toBeNull();
    expect(readTheoryPath("/p/a")).toBeNull();
    rememberTheoryPath("/p/a", "theory/a.md");
    rememberTheoryPath("/p/b", "papers/b.pdf");
    expect(readTheoryPath("/p/a")).toBe("theory/a.md");
    expect(readTheoryPath("/p/b")).toBe("papers/b.pdf");
  });

  it("keeps the visible page distinct from the anchor and reads older sessions", () => {
    const key = "/project::paper.pdf";
    rememberPdfPosition(key, { index: 2, offset: 0.96, page: 4 });
    expect(readPdfPosition(key)).toEqual({ index: 2, offset: 0.96, page: 4 });
    expect(readPdfPosition("/other::paper.pdf")).toBeNull();
    window.localStorage.setItem("heron.pdf-position:" + key, '{"index":2,"offset":0.1}');
    expect(readPdfPosition(key)).toEqual({ index: 2, offset: 0.1 });
  });

  it("ignores invalid PDF positions and invalid labels", () => {
    const key = "/project::paper.pdf";
    for (const raw of ["invalid", "null", '{"index":-1,"offset":0}', '{"index":3,"offset":5}']) {
      window.localStorage.setItem("heron.pdf-position:" + key, raw);
      expect(readPdfPosition(key)).toBeNull();
    }
    rememberPdfPosition(key, { index: 2, offset: 0.96, page: -1 });
    expect(readPdfPosition(key)?.page).toBeUndefined();
  });

  it("keeps only the chosen card and link for a particular paper and project", () => {
    const key = "/a::paper.pdf";
    const pin = { card: "algorithm", link: "reverse" };
    expect(saveReadingPin(key, pin)).toBe(true);
    expect(readReadingPin(key)).toEqual(pin);
    expect(readReadingPin("/b::paper.pdf")).toBeNull();
    expect(readReadingPin("/a::other.pdf")).toBeNull();
    expect(saveReadingPin(key, null)).toBe(true);
    expect(readReadingPin(key)).toBeNull();
    window.localStorage.setItem("heron.reading-pin:" + key, '{"card":"algorithm","link":12}');
    expect(readReadingPin(key)).toBeNull();
  });

  it("rounds and validates scroll offsets", () => {
    rememberTheoryScroll("/p/a::theory/a.md", 123.6);
    expect(readTheoryScroll("/p/a::theory/a.md")).toBe(124);
    expect(readTheoryScroll("/p/a::theory/missing.md")).toBeNull();
    window.localStorage.setItem("heron.theory-scroll:/p/a::x.md", "nope");
    expect(readTheoryScroll("/p/a::x.md")).toBeNull();
  });
});
