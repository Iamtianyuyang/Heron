import assert from "node:assert/strict";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import katex from "katex";
import {
  applyRegionMarks,
  clearRegionMarks,
  setSelectedRegionMark,
} from "../src/lib/theoryMarks.ts";

function root(html) {
  const dom = new JSDOM(`<article id="root">${html}</article>`);
  return dom.window.document.getElementById("root");
}

function anchor(text) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
}

function region(id, start, end, tone = 1) {
  return { id, tone, start: anchor(start), end: anchor(end) };
}

function visibleText(container) {
  const clone = container.cloneNode(true);
  clone.querySelectorAll(".katex-mathml").forEach((node) => node.remove());
  return clone.textContent ?? "";
}

function inlineFormula(source) {
  const rendered = katex.renderToString(source, {
    throwOnError: false,
    strict: "ignore",
  });
  return {
    container: root(`<p>before <span class="math-inline">${rendered}</span> after</p>`),
    rendered,
  };
}

test("wraps and clears a region without changing the text", () => {
  const container = root("<p>alpha beta gamma</p>");
  applyRegionMarks(container, [region("a", "alpha beta", "beta gamma")], null);
  const marks = container.querySelectorAll(".theory-region-mark");
  assert.equal(marks.length, 1);
  assert.equal(marks[0].dataset.regionId, "a");
  assert.equal(marks[0].textContent, "alpha beta gamma");
  assert.equal(container.textContent, "alpha beta gamma");
  clearRegionMarks(container);
  assert.equal(container.querySelectorAll(".theory-region-mark").length, 0);
  assert.equal(container.textContent, "alpha beta gamma");
});

test("keeps existing marks when a region is added", () => {
  const container = root("<p>alpha beta gamma</p><p>delta epsilon</p>");
  applyRegionMarks(container, [region("a", "alpha beta", "beta gamma")], null);
  const first = container.querySelector('[data-region-id="a"]');
  applyRegionMarks(
    container,
    [region("a", "alpha beta", "beta gamma"), region("b", "delta", "epsilon", 3)],
    null,
  );
  assert.equal(container.querySelector('[data-region-id="a"]'), first);
  assert.equal(container.querySelectorAll(".theory-region-mark").length, 2);
  assert.equal(container.querySelector('[data-region-id="b"]').className, "theory-region-mark tone-3");
});

test("rewraps a changed region and unwraps a removed one", () => {
  const container = root("<p>alpha beta gamma</p><p>delta epsilon</p>");
  const regions = [region("a", "alpha beta", "beta gamma"), region("b", "delta", "epsilon")];
  applyRegionMarks(container, regions, null);
  applyRegionMarks(
    container,
    [region("a", "alpha beta", "beta gamma", 5), regions[1]],
    null,
  );
  assert.equal(container.querySelector('[data-region-id="a"]').className, "theory-region-mark tone-5");
  applyRegionMarks(container, [regions[1]], null);
  assert.equal(container.querySelector('[data-region-id="a"]'), null);
  assert.equal(container.querySelectorAll(".theory-region-mark").length, 1);
  assert.equal(container.textContent, "alpha beta gammadelta epsilon");
});

test("applies the selection state to the matching mark", () => {
  const container = root("<p>alpha beta gamma</p>");
  applyRegionMarks(container, [region("a", "alpha", "gamma")], "a");
  assert.equal(container.querySelector(".theory-region-mark").classList.contains("is-selected"), true);
});

test("decorates an inline formula once and leaves KaTeX internals untouched", () => {
  const { container } = inlineFormula("x^2");
  const text = visibleText(container);
  const formula = container.querySelector(".katex");
  const htmlBefore = formula.querySelector(".katex-html").innerHTML;
  const textBefore = container.textContent;

  applyRegionMarks(container, [region("f", text, text, 2)], "f");

  assert.equal(container.querySelectorAll(".katex").length, 1);
  assert.equal(formula.classList.contains("theory-region-mark"), true);
  assert.equal(formula.classList.contains("theory-formula-mark"), true);
  assert.equal(formula.dataset.regionId, "f");
  assert.equal(formula.classList.contains("tone-2"), true);
  assert.equal(formula.classList.contains("is-selected"), true);
  assert.equal(formula.querySelectorAll(".theory-region-mark").length, 0);
  assert.equal(formula.querySelector(".katex-html").innerHTML, htmlBefore);
  assert.equal(container.textContent, textBefore);
  assert.equal(container.querySelectorAll("p > .theory-region-mark").length, 2);
});

test("marks display and multiline formulas as whole nodes", () => {
  const cases = [
    ["display", "\\int_0^1 x\\,dx"],
    ["multiline", "\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}"],
  ];
  for (const [name, source] of cases) {
    const rendered = katex.renderToString(source, {
      displayMode: true,
      throwOnError: false,
      strict: "ignore",
    });
    const container = root(`<div class="math-block">${rendered}</div>`);
    const formula = container.querySelector(".katex");
    const htmlBefore = formula.innerHTML;
    const text = visibleText(container);

    applyRegionMarks(container, [region(name, text, text, 4)], null);

    assert.equal(formula.classList.contains("theory-formula-mark"), true, name);
    assert.equal(formula.querySelectorAll(".theory-region-mark").length, 0, name);
    assert.equal(formula.innerHTML, htmlBefore, name);
    assert.equal(container.querySelectorAll(".katex-display").length, 1, name);

    clearRegionMarks(container);
    assert.equal(container.querySelectorAll(".theory-region-mark").length, 0, name);
    assert.equal(formula.classList.contains("katex"), true, name);
    assert.equal(formula.classList.contains("theory-formula-mark"), false, name);
    assert.equal(formula.hasAttribute("data-region-id"), false, name);
    assert.equal(formula.innerHTML, htmlBefore, name);
  }
});

test("moves the formula highlight when the selected region changes and clears it", () => {
  const rendered = katex.renderToString("x^2", {
    throwOnError: false,
    strict: "ignore",
  });
  const container = root(`<span class="math-inline">${rendered}</span>`);
  const text = visibleText(container);
  const formula = container.querySelector(".katex");

  applyRegionMarks(container, [region("a", text, text)], "a");
  assert.equal(formula.dataset.regionId, "a");
  assert.equal(formula.classList.contains("is-selected"), true);

  applyRegionMarks(container, [region("b", text, text, 3)], "b");
  assert.equal(container.querySelectorAll(".theory-region-mark").length, 1);
  assert.equal(formula.dataset.regionId, "b");
  assert.equal(formula.classList.contains("tone-3"), true);
  assert.equal(formula.classList.contains("is-selected"), true);

  setSelectedRegionMark(container, null);
  assert.equal(formula.classList.contains("is-selected"), false);
  assert.equal(formula.classList.contains("theory-region-mark"), true);

  applyRegionMarks(container, [], null);
  assert.equal(container.querySelectorAll(".theory-region-mark").length, 0);
  assert.equal(formula.classList.contains("katex"), true);
  assert.equal(formula.hasAttribute("data-region-id"), false);
});

test("still wraps ordinary text as fragment spans", () => {
  const container = root("<p>alpha beta gamma</p>");
  applyRegionMarks(container, [region("a", "alpha beta", "beta gamma")], "a");
  const mark = container.querySelector(".theory-region-mark");
  assert.equal(mark.classList.contains("theory-formula-mark"), false);
  assert.equal(mark.textContent, "alpha beta gamma");
  assert.equal(container.querySelector(".katex"), null);
});

test("leaves an ordinary text selection intact around a formula mark", () => {
  const { container } = inlineFormula("x^2");
  const formula = container.querySelector(".katex");
  const formulaText = visibleText(formula);
  const prose = container.querySelector("p").firstChild;
  const selection = container.ownerDocument.getSelection();
  const range = container.ownerDocument.createRange();
  range.setStart(prose, 0);
  range.setEnd(prose, 6);
  selection.removeAllRanges();
  selection.addRange(range);

  applyRegionMarks(container, [region("f", formulaText, formulaText)], "f");
  assert.equal(selection.toString(), "before");
  assert.equal(formula.classList.contains("theory-formula-mark"), true);

  clearRegionMarks(container);
  assert.equal(selection.toString(), "before");
});
