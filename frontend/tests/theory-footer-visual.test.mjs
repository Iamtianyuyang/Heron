import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";

const sourceRoot = path.join(import.meta.dirname, "..", "src");
const theoryPanel = readFileSync(path.join(sourceRoot, "panels/TheoryPanel.vue"), "utf8");
const docReader = readFileSync(path.join(sourceRoot, "components/DocReader.vue"), "utf8");
const markdown = readFileSync(path.join(sourceRoot, "lib/markdown.ts"), "utf8");
const sourceEditor = readFileSync(path.join(sourceRoot, "components/SourceEditor.vue"), "utf8");
const appCss = readFileSync(path.join(sourceRoot, "styles/app.css"), "utf8");
const outputPanel = readFileSync(path.join(sourceRoot, "components/OutputPanel.vue"), "utf8");

function rule(source, selector) {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const matches = [...source.matchAll(new RegExp(`${escaped}\\s*\\{([^}]*)\\}`, "g"))];
  assert.ok(matches.length > 0, `missing CSS rule: ${selector}`);
  return matches.map((match) => match[1]).join("\n");
}

test("the reading footer keeps the region and link lists reachable in one row", () => {
  const footer = rule(theoryPanel, ".doc-footer");
  assert.match(footer, /height:\s*32px/);
  assert.match(footer, /display:\s*flex/);
  assert.match(footer, /flex:\s*none/);
  assert.match(theoryPanel, /selectedRegion\?\.label \?\? workspace\.state\.theoryPath/);
  assert.match(rule(theoryPanel, ".doc-footer-count"), /height:\s*28px/);
  assert.match(rule(theoryPanel, ".doc-footer-count"), /font:\s*var\(--type-meta\)/);
  assert.match(rule(theoryPanel, ".doc-footer-context"), /font-size:\s*var\(--type-meta\)/);
});

test("disclosure rows are 28px with single-line ellipsis labels", () => {
  const row = rule(theoryPanel, ".doc-footer-panel .doc-region");
  assert.match(row, /min-height:\s*28px/);
  assert.match(row, /font-size:\s*var\(--type-meta\)/);
  assert.match(row, /white-space:\s*nowrap/);

  const label = rule(theoryPanel, ".doc-footer-panel .doc-region-label");
  assert.match(label, /text-overflow:\s*ellipsis/);
  assert.match(label, /white-space:\s*nowrap/);
  assert.match(label, /overflow:\s*hidden/);
  assert.doesNotMatch(label, /overflow-wrap:\s*anywhere/);

  const unbound = rule(theoryPanel, ".doc-region-unbound");
  assert.match(unbound, /white-space:\s*nowrap/);
  assert.match(unbound, /font:\s*var\(--type-meta\)/);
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

test("the horizontal scroll track stays outside the text view", () => {
  assert.match(sourceEditor, /horizontal: "hidden"/);
  assert.match(sourceEditor, /class="code-hscroll"/);
  assert.match(sourceEditor, /class="code-hscroll-track"/);
  assert.doesNotMatch(sourceEditor, /has-horizontal-overflow/);
});

test("quotes use a one-pixel side border", () => {
  assert.match(rule(docReader, ".doc-markdown :deep(blockquote)"), /border-left:\s*1px/);
  assert.doesNotMatch(docReader, /border-left:\s*3px/);
});

test("functional chrome text meets the 12px and contrast floor", () => {
  const switcherPath = rule(appCss, ".project-switcher-path");
  assert.match(switcherPath, /color:\s*var\(--ink-2\)/);
  assert.match(switcherPath, /font:\s*var\(--type-meta\)\/1\.3 var\(--mono\)/);
  assert.match(rule(theoryPanel, ".doc-tool-count"), /font:\s*var\(--type-meta\)/);
  assert.match(rule(theoryPanel, ".doc-footer-context"), /font-size:\s*var\(--type-meta\)/);
  assert.match(rule(outputPanel, ".out-status"), /font:\s*var\(--type-meta\)/);
  assert.match(rule(outputPanel, ".out-hint"), /font-size:\s*var\(--type-meta\)/);
  assert.match(appCss, /--muted:\s*var\(--ink-2\)/);
});

test("notice tones separate success from danger and keep aria-live", () => {
  assert.doesNotMatch(rule(theoryPanel, ".doc-link-notice"), /--danger-soft/);
  assert.match(rule(theoryPanel, ".doc-link-notice.is-success"), /--accent-soft/);
  assert.match(rule(theoryPanel, ".doc-link-notice.is-danger"), /--danger-soft/);
  assert.match(theoryPanel, /aria-live="polite"/);
  assert.match(theoryPanel, /doc-notice-tone/);
});
