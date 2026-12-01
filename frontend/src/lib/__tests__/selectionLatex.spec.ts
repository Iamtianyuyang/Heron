// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { latexForSelection } from "../selectionLatex";

function selected(root: HTMLElement): Range {
  const range = document.createRange();
  range.selectNodeContents(root);
  return range;
}

describe("latexForSelection", () => {
  it("returns exact renderer source only for a complete inline or block formula", () => {
    document.body.innerHTML = '<p>before <span class="math-inline"><span class="katex"><math><semantics><annotation encoding="application/x-tex">\\alpha + \\beta</annotation></semantics></math><span class="katex-html">α + β</span></span></span> after</p><div class="math-block"><span class="katex"><annotation encoding="application/x-tex">\\begin{aligned}x&=1\\\\y&=2\\end{aligned}</annotation></span></div>';
    const inline = document.querySelector<HTMLElement>(".math-inline")!;
    const block = document.querySelector<HTMLElement>(".math-block")!;
    expect(latexForSelection(selected(inline))).toBe("\\alpha + \\beta");
    expect(latexForSelection(selected(block))).toBe("\\begin{aligned}x&=1\\\\y&=2\\end{aligned}");
  });

  it("does not invent LaTeX for prose or partial formula selections", () => {
    document.body.innerHTML = '<p>plain <span class="math-inline"><annotation encoding="application/x-tex">x_1</annotation><span id="visible">x1</span></span></p>';
    const prose = document.createRange();
    prose.selectNodeContents(document.querySelector("p")!);
    expect(latexForSelection(prose)).toBeNull();
    const text = document.getElementById("visible")!.firstChild!;
    const partial = document.createRange();
    partial.setStart(text, 0);
    partial.setEnd(text, 1);
    expect(latexForSelection(partial)).toBeNull();
    expect(latexForSelection(selected(document.querySelector("p")!))).toBeNull();
  });
});
