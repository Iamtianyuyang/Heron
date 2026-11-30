import assert from "node:assert/strict";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import {
  applyRegionMarks,
  clearRegionMarks,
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
