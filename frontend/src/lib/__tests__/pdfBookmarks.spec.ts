import { describe, expect, it, vi } from "vitest";
import { bookmarkPageIndex, flattenPdfBookmarks, resolvePdfBookmarks } from "../pdfBookmarks";

describe("PDF bookmarks", () => {
  it("keeps document order and nesting, but omits non-local targets", () => {
    expect(flattenPdfBookmarks([
      { title: " Overview ", dest: [0], items: [
        { title: "Method", dest: "method", items: [] },
      ] },
      { title: "External", dest: null, items: [] },
      { title: "Group", dest: null, items: [
        { title: "Results", dest: [2], items: [] },
      ] },
    ])).toEqual([
      { title: "Overview", dest: [0], depth: 0 },
      { title: "Method", dest: "method", depth: 1 },
      { title: "Results", dest: [2], depth: 0 },
    ]);
  });

  it("resolves integer, indirect and named destinations to zero-based indices", async () => {
    const ref = { num: 12, gen: 0 };
    const pdf = { numPages: 3, getDestination: vi.fn().mockResolvedValue([ref]), getPageIndex: vi.fn().mockResolvedValue(2) };
    expect(await bookmarkPageIndex(pdf, [0])).toBe(0);
    expect(await bookmarkPageIndex(pdf, [ref])).toBe(2);
    expect(await bookmarkPageIndex(pdf, "results")).toBe(2);
    expect(pdf.getDestination).toHaveBeenCalledWith("results");
    expect(pdf.getPageIndex).toHaveBeenCalledWith(ref);
  });

  it("resolves every bookmark once and keeps unresolvable entries", async () => {
    const pdf = {
      numPages: 3,
      getDestination: vi.fn(async (id: string) => (id === "a" ? [{ num: 1, gen: 0 }] : null)),
      getPageIndex: vi.fn(async () => 1),
    };
    const rows = await resolvePdfBookmarks(
      pdf,
      flattenPdfBookmarks([
        { title: "A", dest: "a", items: [{ title: "Bad", dest: "bad", items: [] }] },
      ]),
    );
    expect(rows.map((row) => [row.title, row.page, row.depth])).toEqual([
      ["A", 2, 0],
      ["Bad", null, 1],
    ]);
    expect(pdf.getDestination).toHaveBeenCalledTimes(2);
  });

  it("does not jump on missing or out-of-bounds destinations", async () => {
    const pdf = { numPages: 3, getDestination: vi.fn().mockResolvedValue(null), getPageIndex: vi.fn() };
    for (const dest of ["missing", [3], [-1], [1.5], [], [{ num: 1 }]]) {
      expect(await bookmarkPageIndex(pdf, dest)).toBeNull();
    }
    expect(pdf.getPageIndex).not.toHaveBeenCalled();
  });
});
