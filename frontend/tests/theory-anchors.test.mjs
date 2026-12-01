import assert from "node:assert/strict";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import {
  captureQuote,
  captureRegionAnchors,
  normalizeQuote,
  quoteHash,
  resolveQuote,
  resolveQuoteLoose,
  selectionQuote,
} from "../src/lib/theoryAnchors.ts";

function root(html) {
  const dom = new JSDOM(`<article id="root">${html}</article>`);
  return dom.window.document.getElementById("root");
}

function select(container, selector, start, end) {
  const node = container.querySelector(selector).firstChild;
  const range = container.ownerDocument.createRange();
  range.setStart(node, start);
  range.setEnd(node, end);
  return range;
}

test("captures and resolves a text quote with context", () => {
  const container = root("<p>Hello world, again.</p>");
  const quote = captureQuote(container, select(container, "p", 6, 11));
  assert.equal(quote.text, "world");
  assert.equal(quote.prefix, "Hello ");
  assert.equal(quote.suffix, ", again.");
  assert.equal(quote.ordinal, 1);
  const resolved = resolveQuote(container, quote);
  assert.equal(resolved.range.toString(), "world");
});

test("captures a paragraph selection that ends on the next element boundary", () => {
  const dom = new JSDOM(
    `<article id="root"><p>Hello world, again.</p></article><footer><span id="tail">tail</span></footer>`,
  );
  const container = dom.window.document.getElementById("root");
  const range = dom.window.document.createRange();
  range.setStart(container.querySelector("p").firstChild, 0);
  range.setEnd(dom.window.document.getElementById("tail").firstChild, 0);
  assert.equal(container.contains(range.commonAncestorContainer), false);
  const quote = captureQuote(container, range);
  assert.equal(quote.text, "Hello world, again.");
  assert.equal(resolveQuote(container, quote).range.toString(), "Hello world, again.");
});

test("uses occurrence and prefix to disambiguate repeated text", () => {
  const container = root("<p>alpha</p><p>beta</p><p>alpha</p>");
  const third = container.querySelectorAll("p")[2].firstChild;
  const range = container.ownerDocument.createRange();
  range.setStart(third, 0);
  range.setEnd(third, 5);
  const quote = captureQuote(container, range);
  assert.equal(quote.ordinal, 2);
  const resolved = resolveQuote(container, { ...quote, ordinal: 1 });
  assert.equal(
    resolved.range.startContainer,
    container.querySelectorAll("p")[2].firstChild,
  );
});

test("resolves a draft quote that differs only in whitespace", () => {
  const container = root("<p>First line here.</p><p>Second part there.</p>");
  const resolved = resolveQuoteLoose(
    container,
    "First line\nhere.  Second part\nthere.",
  );
  assert.ok(resolved);
  assert.equal(resolved.range.startContainer.data, "First line here.");
  assert.equal(resolved.range.endContainer.data, "Second part there.");
  assert.equal(resolveQuoteLoose(container, "missing text"), null);
});

test("builds distinct start and end anchors for a region", () => {
  const paragraph = "alpha beta gamma delta epsilon ".repeat(6).trimEnd();
  const container = root(`<p>${paragraph}</p>`);
  const anchors = captureRegionAnchors(
    container,
    select(container, "p", 0, paragraph.length),
  );
  assert.equal(anchors.start.text, paragraph.slice(0, 60));
  assert.equal(anchors.end.text, paragraph.slice(-60));
  assert.notEqual(anchors.start.text, anchors.end.text);
  assert.equal(
    resolveQuote(container, anchors.start).range.toString(),
    anchors.start.text,
  );
  assert.equal(
    resolveQuote(container, anchors.end).range.toString(),
    anchors.end.text,
  );
});

test("returns null when the selected text was removed", () => {
  const container = root("<p>Hello world.</p>");
  const quote = captureQuote(container, select(container, "p", 6, 11));
  container.querySelector("p").textContent = "Hello there.";
  assert.equal(resolveQuote(container, quote), null);
});

test("ignores hidden KaTeX MathML duplicates", () => {
  const container = root(
    '<p>before <span class="katex"><span class="katex-mathml">MATH</span><span class="katex-html">VISIBLE</span></span> after</p>',
  );
  const quote = captureQuote(container, select(container, "p", 0, 6));
  assert.equal(quote.text, "before");
  assert.doesNotMatch(quote.suffix, /MATH/);
  assert.match(quote.suffix, /VISIBLE/);
});

test("hashes normalized quote text deterministically", async () => {
  assert.equal(normalizeQuote("  a\r\nb  "), "a\nb");
  const first = await quoteHash("world");
  const second = await quoteHash("world");
  assert.match(first, /^sha256:[0-9a-f]{64}$/);
  assert.equal(first, second);
});

test("selectionQuote returns null without a document selection", () => {
  const container = root("<p>Hello</p>");
  assert.equal(selectionQuote(container), null);
});

test("captures a selection that starts and ends on element boundaries", () => {
  const container = root(
    '<p>alpha <span class="katex-mathml">X</span>beta</p><p>gamma delta</p>',
  );
  const paragraphs = container.querySelectorAll("p");
  const range = container.ownerDocument.createRange();
  range.setStart(paragraphs[0], 0);
  range.setEnd(paragraphs[1], paragraphs[1].childNodes.length);
  const quote = captureQuote(container, range);
  assert.ok(quote);
  assert.equal(quote.text, "alpha betagamma delta");
});
