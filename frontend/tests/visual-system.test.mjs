import assert from "node:assert/strict";
import { globSync, readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { CONNECTOR_RAIL_WIDTH, THEORY_MIN_WIDTH, CODE_MIN_WIDTH, READING_SPLIT_MIN_WIDTH } from "../src/lib/readingLayout.ts";

const root = path.resolve(import.meta.dirname, "../src");
const read = file => readFileSync(path.join(root, file), "utf8");
const css = read("styles/visual-system.css");
const dimensions = source => new Map([...source.matchAll(/--([\w-]+):\s*(\d+)px;/g)].map(([, key, n]) => [key, +n]));
const px = dimensions(css.match(/:root\s*\{([^}]+)\}/)[1]);

test("desktop type scale and toolbar sizes match the standard", () => {
  for (const [name, value] of Object.entries({
    "type-meta": 12, "type-ui": 13, "type-label": 13, "type-prose": 15, "type-section": 16,
    "type-heading": 18, "type-title": 22, "type-brand": 28, "type-code": 13,
    "line-meta": 17, "line-ui": 19, "line-code": 20, "line-prose": 25,
    "line-section": 22, "line-title": 30, "line-brand": 36,
    "target-min": 24, "control-dense": 26, "control-default": 30, "bar-pane": 34, "bar-app": 46, "bar-pair": 42,
  })) assert.equal(px.get(name), value, name);
  for (const n of [1, 2, 3, 4, 5, 6, 8]) assert.equal(px.get("space-" + n), 4 * n);
  assert.match(read("main.ts"), /import ".\/styles\/visual-system.css"/);
});

test("large screens show more code while the light navigation and controls stay compact", () => {
  const keys = ["type-meta", "type-ui", "type-label", "type-prose", "type-section", "type-heading",
    "type-code", "line-code", "control-dense", "control-default", "bar-app", "bar-pair", "bar-pane"];
  const current = new Map(px);
  for (const [width, height, expected] of [
    [1500, 780, [12, 13, 13, 15, 16, 18, 14, 21, 26, 30, 46, 42, 34]],
    [2160, 1100, [12, 13, 13, 16, 16, 18, 14, 22, 26, 30, 46, 42, 34]],
  ]) {
    const condition = `@media (min-width: ${width}px) and (min-height: ${height}px)`;
    assert.ok(css.includes(condition));
    for (const [k, v] of dimensions(css.split(condition)[1].split("}")[0])) current.set(k, v);
    assert.deepEqual(keys.map(key => current.get(key)), expected, condition);
  }
  assert.match(css, /@media \(max-height: 740px\)[^}]*--bar-pair: 38px/);
  assert.match(css, /\.desk-library[^}]+color-scheme: light/);
});

test("the rail fits an icon and both panes fit at the split breakpoint", () => {
  assert.equal(CONNECTOR_RAIL_WIDTH, px.get("target-min"));
  assert.deepEqual([THEORY_MIN_WIDTH, CODE_MIN_WIDTH, READING_SPLIT_MIN_WIDTH], [392, 480, 896]);
  assert.equal(THEORY_MIN_WIDTH + CODE_MIN_WIDTH + CONNECTOR_RAIL_WIDTH, READING_SPLIT_MIN_WIDTH);
  assert.match(css, /--library-width: clamp\(218px, 16\.5vw, 252px\)/);
});

test("component and global CSS use the shared type scale", () => {
  const files = globSync("**/*.{vue,css}", { cwd: root });
  assert.ok(files.includes("App.vue"));
  for (const file of files) {
    const source = read(file).replace(/\/\*[\s\S]*?\*\//g, "");
    const literal = source.match(/\bfont(?:-size)?\s*:\s*(?:[\w-]+\s+)*[\d.]+(?:px|rem|pt)\b/i);
    assert.ok(!literal, file + " uses " + literal?.[0] + ". Choose a --type-* variable.");
    for (const [, token] of source.matchAll(/var\(--(type-[\w-]+)/g)) assert.ok(px.has(token), file + " uses unknown " + token);
  }
});

test("motion uses shared tokens, named properties and reduced-motion fallbacks", () => {
  const motion = read("styles/motion.css");
  assert.match(read("main.ts"), /import "\.\/styles\/motion\.css"/);
  assert.match(css, /--duration-drawer: 240ms;/);
  assert.match(css, /--ease-drawer: cubic-bezier\(\.32,\.72,0,1\);/);
  assert.match(motion, /@media \(prefers-reduced-motion: reduce\)/);
  assert.match(motion, /\.context-menu\s*\{[^}]*animation: menu-drop/);
  assert.doesNotMatch(motion, /transition:\s*all\b/);
  assert.doesNotMatch(motion, /scale\(0\)/);
  assert.match(read("components/ReadingDesk.vue"), /@media \(max-width: 1149px\) and \(prefers-reduced-motion: reduce\)/);
  assert.match(read("components/ReadingIndex.vue"), /details::details-content/);
});
