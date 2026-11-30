import { beforeEach, describe, expect, it } from "vitest";
import {
  readTheoryPath,
  readTheoryScroll,
  rememberTheoryPath,
  rememberTheoryScroll,
} from "../theorySession";

beforeEach(() => {
  window.localStorage.clear();
});

describe("theory session memory", () => {
  it("remembers the last document per project", () => {
    expect(readTheoryPath(null)).toBeNull();
    expect(readTheoryPath("/p/a")).toBeNull();
    rememberTheoryPath("/p/a", "theory/a.md");
    rememberTheoryPath("/p/b", "papers/b.pdf");
    expect(readTheoryPath("/p/a")).toBe("theory/a.md");
    expect(readTheoryPath("/p/b")).toBe("papers/b.pdf");
  });

  it("rounds and validates scroll offsets", () => {
    rememberTheoryScroll("/p/a::theory/a.md", 123.6);
    expect(readTheoryScroll("/p/a::theory/a.md")).toBe(124);
    expect(readTheoryScroll("/p/a::theory/missing.md")).toBeNull();
    window.localStorage.setItem("heron.theory-scroll:/p/a::x.md", "nope");
    expect(readTheoryScroll("/p/a::x.md")).toBeNull();
  });
});
