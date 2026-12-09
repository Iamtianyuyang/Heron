import { describe, expect, it } from "vitest";
import type { LineAnchor, RectLike } from "../connectorGeometry";
import {
  DEFAULT_CODE_PADDING,
  DEFAULT_THEORY_PADDING,
  codeFrameRect,
  distributeAnchorYs,
  frameRectFor,
  normalizeFramePadding,
  parseFrameStore,
  resizePadding,
  unionRects,
} from "../regionFrames";

function rect(left: number, top: number, width: number, height: number): RectLike {
  return { left, top, right: left + width, bottom: top + height, width, height };
}

function line(top: number, viewportTop = 100, viewportBottom = 700): LineAnchor {
  return {
    top,
    left: 60,
    height: 22,
    visible: top >= viewportTop && top + 22 <= viewportBottom,
    side: top < viewportTop ? "above" : top + 22 > viewportBottom ? "below" : null,
    viewportTop,
    viewportBottom,
  };
}

describe("unionRects", () => {
  it("ignores empty fragments and covers every real fragment", () => {
    const union = unionRects([rect(10, 20, 0, 8), rect(10, 20, 80, 20), rect(30, 200, 40, 20)]);
    expect(union).toMatchObject({ left: 10, top: 20, right: 90, bottom: 220 });
  });

  it("returns null without a measurable fragment", () => {
    expect(unionRects([])).toBeNull();
    expect(unionRects([rect(0, 0, 0, 0)])).toBeNull();
  });
});

describe("frameRectFor", () => {
  const viewport = rect(100, 50, 400, 600);

  it("expands the fragment union by the saved padding", () => {
    const frame = frameRectFor([rect(130, 120, 200, 40)], DEFAULT_THEORY_PADDING, viewport);
    expect(frame).toMatchObject({
      left: 120,
      top: 114,
      right: 342,
      bottom: 170,
      clipped: false,
    });
  });

  it("clips a frame to the visible pane and marks it clipped", () => {
    const frame = frameRectFor([rect(130, 60, 200, 40)], { ...DEFAULT_THEORY_PADDING, top: 30 }, viewport);
    expect(frame).toMatchObject({ top: 50, clipped: true });
  });

  it("drops a frame that is entirely outside the pane", () => {
    expect(frameRectFor([rect(130, -200, 200, 40)], DEFAULT_THEORY_PADDING, viewport)).toBeNull();
    expect(frameRectFor([rect(130, 900, 200, 40)], DEFAULT_THEORY_PADDING, viewport)).toBeNull();
  });
});

describe("codeFrameRect", () => {
  const editor = rect(500, 100, 600, 600);

  it("spans the text column from the first line top to the last line bottom", () => {
    const frame = codeFrameRect(
      { start: line(200), end: line(420), editor, contentLeft: 560 },
      DEFAULT_CODE_PADDING,
    );
    expect(frame).toMatchObject({ left: 548, top: 196, right: 1090, bottom: 448, clipped: false });
  });

  it("clips a code range scrolled out of the editor viewport", () => {
    const frame = codeFrameRect(
      { start: line(60, 100, 700), end: line(680, 100, 700), editor, contentLeft: 560 },
      DEFAULT_CODE_PADDING,
    );
    expect(frame).toMatchObject({ top: 100, clipped: true });
  });
});

describe("distributeAnchorYs", () => {
  it("centers a single link", () => {
    expect(distributeAnchorYs(100, 200, 1)).toEqual([150]);
  });

  it("spreads ordered links without touching the frame corners", () => {
    const ys = distributeAnchorYs(100, 220, 3);
    expect(ys).toHaveLength(3);
    expect(ys[0]).toBeGreaterThan(100);
    expect(ys[2]).toBeLessThan(220);
    expect(ys[0]).toBeLessThan(ys[1]);
    expect(ys[1]).toBeLessThan(ys[2]);
  });
});

describe("frame persistence", () => {
  it("reads valid entries and drops malformed ones", () => {
    const store = parseFrameStore(
      JSON.stringify({
        "region:reg_a": { left: 4, top: 5, right: 6, bottom: 7 },
        "link:lnk_b": { left: "wide", top: -20, right: 9999, bottom: 2 },
        broken: [],
        nope: null,
      }),
    );
    expect(store["region:reg_a"]).toEqual({ left: 4, top: 5, right: 6, bottom: 7 });
    expect(store["link:lnk_b"]).toEqual({ left: 10, top: 0, right: 240, bottom: 2 });
    expect(store.broken).toBeUndefined();
    expect(store.nope).toBeUndefined();
  });

  it("survives corrupt JSON and non-object payloads", () => {
    expect(parseFrameStore("{")).toEqual({});
    expect(parseFrameStore("[]")).toEqual({});
    expect(parseFrameStore(null)).toEqual({});
  });

  it("clamps a dragged edge and keeps the opposite edge unchanged", () => {
    const base = { left: 10, top: 10, right: 10, bottom: 10 };
    expect(resizePadding(base, "se", 20, 15)).toEqual({ left: 10, top: 10, right: 30, bottom: 25 });
    expect(resizePadding(base, "nw", -4, -6)).toEqual({ left: 14, top: 16, right: 10, bottom: 10 });
    expect(resizePadding(base, "se", -50, -50)).toEqual({ left: 10, top: 10, right: 0, bottom: 0 });
  });

  it("falls back to the default for missing values only", () => {
    expect(normalizeFramePadding({ left: 3 }, DEFAULT_THEORY_PADDING)).toEqual({
      left: 3,
      top: DEFAULT_THEORY_PADDING.top,
      right: DEFAULT_THEORY_PADDING.right,
      bottom: DEFAULT_THEORY_PADDING.bottom,
    });
  });
});
