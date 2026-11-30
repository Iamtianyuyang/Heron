import { describe, expect, it } from "vitest";
import { findTextRanges } from "../theoryAnchors";

function container(html: string): HTMLElement {
  const element = document.createElement("div");
  element.innerHTML = html;
  return element;
}

describe("findTextRanges", () => {
  it("finds case-insensitive matches across element boundaries", () => {
    const root = container(
      "<p>Self-<span>Attention</span> is all you need. SELF-ATTENTION again.</p>",
    );
    const ranges = findTextRanges(root, "self-attention");
    expect(ranges.map((range) => range.toString())).toEqual([
      "Self-Attention",
      "SELF-ATTENTION",
    ]);
  });

  it("matches phrases across line breaks and non-breaking spaces", () => {
    const root = container(
      "<p>Attention\n<span>is\u00a0all</span> you\n need.</p>",
    );
    const ranges = findTextRanges(root, "attention is all you need");
    expect(ranges).toHaveLength(1);
    expect(ranges[0].toString().replace(/\s+/g, " ")).toBe(
      "Attention is all you need",
    );
  });

  it("joins hyphenated line breaks and hyphenated words", () => {
    const root = container(
      "<p>Self-\nattention is powerful. Self- attention too. selfattention.</p>",
    );
    const ranges = findTextRanges(root, "self-attention");
    expect(ranges).toHaveLength(3);
    expect(ranges[0].toString().replace(/\s+/g, " ")).toBe(
      "Self- attention",
    );
    expect(findTextRanges(root, "selfattention")).toHaveLength(3);
    expect(
      findTextRanges(container("<p>self-\nattention only</p>"), "self attention"),
    ).toHaveLength(0);
  });

  it("skips hidden math, ignores blank queries, and respects the limit", () => {
    const root = container(
      '<p>loss <span class="katex-mathml">loss</span> loss loss</p>',
    );
    expect(findTextRanges(root, "loss").map((range) => range.toString())).toEqual([
      "loss",
      "loss",
      "loss",
    ]);
    expect(findTextRanges(root, "   ")).toEqual([]);
    expect(findTextRanges(root, "loss", 2)).toHaveLength(2);
  });
});
