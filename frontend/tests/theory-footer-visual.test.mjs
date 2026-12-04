import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";

const sourceRoot = path.join(import.meta.dirname, "..", "src");
const theoryPanel = readFileSync(path.join(sourceRoot, "panels/TheoryPanel.vue"), "utf8");
const docReader = readFileSync(path.join(sourceRoot, "components/DocReader.vue"), "utf8");
const markdown = readFileSync(path.join(sourceRoot, "lib/markdown.ts"), "utf8");

function rule(source, selector) {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const match = new RegExp(`${escaped}\\s*\\{([^}]*)\\}`).exec(source);
  assert.ok(match, `missing CSS rule: ${selector}`);
  return match[1];
}

test("the footer stays 32px and its buttons use 28px hit targets", () => {
  assert.match(rule(theoryPanel, ".doc-footer"), /height:\s*32px/);
  assert.match(rule(theoryPanel, ".doc-footer-count"), /height:\s*28px/);
  assert.match(rule(theoryPanel, ".doc-footer-count"), /font:\s*12px/);
  assert.match(rule(theoryPanel, ".doc-footer-context"), /font-size:\s*12px/);
});

test("disclosure rows are 28px with single-line ellipsis labels", () => {
  const row = rule(theoryPanel, ".doc-footer-panel .doc-region");
  assert.match(row, /min-height:\s*28px/);
  assert.match(row, /font-size:\s*12px/);
  assert.match(row, /white-space:\s*nowrap/);

  const label = rule(theoryPanel, ".doc-footer-panel .doc-region-label");
  assert.match(label, /text-overflow:\s*ellipsis/);
  assert.match(label, /white-space:\s*nowrap/);
  assert.match(label, /overflow:\s*hidden/);
  assert.doesNotMatch(label, /overflow-wrap:\s*anywhere/);

  const unbound = rule(theoryPanel, ".doc-region-unbound");
  assert.match(unbound, /white-space:\s*nowrap/);
  assert.match(unbound, /font:\s*11px/);
  const panel = rule(theoryPanel, ".doc-footer-panel");
  assert.doesNotMatch(panel, /position:\s*fixed/);
  assert.match(panel, /width:\s*min\(560px, calc\(100% - 24px\)\)/);
  assert.match(panel, /overflow:\s*auto/);
  assert.match(rule(theoryPanel, ".doc-footer-panel-close"), /width:\s*28px/);
});

test("heading anchors stay hidden at rest and never render a bare hash", () => {
  const base = rule(docReader, ".doc-markdown :deep(.doc-heading-anchor)");
  assert.match(base, /opacity:\s*0;/);
  assert.doesNotMatch(docReader, /opacity:\s*0\.35/);
  assert.doesNotMatch(markdown, />#<\/a>/);
  assert.match(markdown, /aria-label="\$\{escapeAttribute\(label\)\}"/);
  assert.match(markdown, /class="doc-heading-anchor"/);
});

test("notice tones separate success from danger and keep aria-live", () => {
  assert.doesNotMatch(rule(theoryPanel, ".doc-link-notice"), /--danger-soft/);
  assert.match(rule(theoryPanel, ".doc-link-notice.is-success"), /--accent-soft/);
  assert.match(rule(theoryPanel, ".doc-link-notice.is-danger"), /--danger-soft/);
  assert.match(theoryPanel, /aria-live="polite"/);
  assert.match(theoryPanel, /doc-notice-tone/);
});
