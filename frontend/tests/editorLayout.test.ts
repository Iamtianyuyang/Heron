import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_SPLIT_RATIO,
  MIN_CODE_WIDTH,
  MIN_SPLIT_WIDTH,
  MIN_THEORY_WIDTH,
  SPLIT_HANDLE_WIDTH,
  clampSplitRatio,
  hasHorizontalOverflow,
  horizontalScrollbarGeometry,
  resolveEditorLayout,
} from "../src/lib/editorLayout.ts";
import {
  sanitizeTabsState,
  sanitizeViewPreferences,
  sanitizeViewMemory,
} from "../src/lib/editorSession.ts";

test("split stays readable at the minimum width", () => {
  const ratio = clampSplitRatio(0.95, MIN_SPLIT_WIDTH);
  const usable = MIN_SPLIT_WIDTH - SPLIT_HANDLE_WIDTH;
  assert.ok((ratio * usable) >= MIN_CODE_WIDTH - 0.001);
  assert.ok(((1 - ratio) * usable) >= MIN_THEORY_WIDTH - 0.001);
});

test("split keeps the default ratio when both panes fit", () => {
  assert.equal(clampSplitRatio(DEFAULT_SPLIT_RATIO, 1200), DEFAULT_SPLIT_RATIO);
});

test("split clamps the theory pane to its readable minimum", () => {
  const ratio = clampSplitRatio(0.02, 1200);
  const theory = (1 - ratio) * (1200 - SPLIT_HANDLE_WIDTH);
  assert.ok(theory >= MIN_THEORY_WIDTH - 0.001);
});

test("split clamps the code pane to its readable minimum", () => {
  const ratio = clampSplitRatio(0.98, 1200);
  const code = ratio * (1200 - SPLIT_HANDLE_WIDTH);
  assert.ok(code <= 1200 - SPLIT_HANDLE_WIDTH - MIN_THEORY_WIDTH + 0.001);
  assert.ok(code >= MIN_CODE_WIDTH - 0.001);
});

test("invalid ratios fall back to the default", () => {
  assert.equal(clampSplitRatio(Number.NaN, 1200), DEFAULT_SPLIT_RATIO);
  assert.equal(clampSplitRatio(Number.POSITIVE_INFINITY, 1200), DEFAULT_SPLIT_RATIO);
});

test("narrow centers degrade to tab switching", () => {
  assert.equal(resolveEditorLayout(false, 1920), "code");
  assert.equal(resolveEditorLayout(true, 0), "code");
  assert.equal(resolveEditorLayout(true, MIN_SPLIT_WIDTH - 1), "narrow");
  assert.equal(resolveEditorLayout(true, MIN_SPLIT_WIDTH), "split");
  assert.equal(resolveEditorLayout(true, 1920), "split");
});

test("tab state drops duplicates and non-string paths", () => {
  const state = sanitizeTabsState({
    openPaths: ["code/a.py", "code/a.py", 7, "", "theory/b.md"],
    selectedPath: "theory/b.md",
  });
  assert.deepEqual(state, {
    openPaths: ["code/a.py", "theory/b.md"],
    selectedPath: "theory/b.md",
  });
});

test("tab state rejects malformed payloads", () => {
  assert.equal(sanitizeTabsState(null), null);
  assert.equal(sanitizeTabsState({ selectedPath: "a" }), null);
});

test("view preferences reject ratios outside the split range", () => {
  assert.equal(sanitizeViewPreferences({ split: true, ratio: 0 }), null);
  assert.equal(sanitizeViewPreferences({ split: true, ratio: 1 }), null);
  assert.equal(sanitizeViewPreferences({ split: "yes", ratio: 0.5 }), null);
  assert.deepEqual(sanitizeViewPreferences({ split: true, ratio: 0.56 }), {
    split: true,
    ratio: 0.56,
  });
});

test("view memory drops non-object entries and caps the list", () => {
  const memory: Record<string, unknown> = {};
  for (let index = 0; index < 70; index += 1) {
    memory[`code/file-${index}.py`] = { cursorState: [] };
  }
  memory["code/broken.py"] = "not-a-view-state";
  const sanitized = sanitizeViewMemory(memory);
  assert.ok(sanitized);
  assert.equal(Object.keys(sanitized).length, 60);
  assert.equal("code/broken.py" in sanitized, false);
  assert.equal("code/file-69.py" in sanitized, true);
});

test("horizontal overflow is only reported when content exceeds the viewport", () => {
  assert.equal(hasHorizontalOverflow(753, 588), true);
  assert.equal(hasHorizontalOverflow(588, 588), false);
  assert.equal(hasHorizontalOverflow(589, 588), false);
  assert.equal(hasHorizontalOverflow(590, 588), true);
  assert.equal(hasHorizontalOverflow(Number.NaN, 588), false);
});

test("horizontal scrollbar geometry keeps a minimum thumb and maps the ends", () => {
  const wide = horizontalScrollbarGeometry(753, 588, 0, 300);
  assert.equal(wide.maxScroll, 165);
  assert.equal(wide.thumbLeft, 0);
  assert.ok(Math.abs(wide.thumbWidth - 234.26) < 0.1);
  const middle = horizontalScrollbarGeometry(753, 588, 82.5, 300);
  assert.ok(Math.abs(middle.thumbLeft - (300 - middle.thumbWidth) / 2) < 0.1);
  const end = horizontalScrollbarGeometry(753, 588, 165, 300);
  assert.ok(Math.abs(end.thumbLeft - (300 - end.thumbWidth)) < 0.1);
  assert.equal(horizontalScrollbarGeometry(400, 588, 0, 300).thumbWidth, 300);
  assert.ok(horizontalScrollbarGeometry(5000, 100, 0, 300).thumbWidth >= 24);
  assert.deepEqual(horizontalScrollbarGeometry(Number.NaN, 588, 0, 300), {
    maxScroll: 0, thumbWidth: 0, thumbLeft: 0,
  });
});
