import type { LineAnchor, RectLike } from "./connectorGeometry";

/**
 * A region frame outlines a theory region and the code range linked to it.
 * Frames are view state: the saved padding around each block lives in
 * localStorage per project, never in `theory/links.yaml`.
 */
export interface FramePadding {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface FrameRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
  /** The content block extends beyond the visible pane, so handles are hidden. */
  clipped: boolean;
  /** The label band is fully inside the frame and clear of every text row. */
  labelVisible: boolean;
  /** Where the label may be drawn; only meaningful when labelVisible. */
  labelTop: number;
}

export interface FrameStore {
  [key: string]: FramePadding;
}

// The top padding reserves a quiet band for the frame label, so an always
// visible name never sits on a code line or a paragraph.
export const REGION_LABEL_HEIGHT = 12;
export const REGION_LABEL_GAP = 4;
export const CODE_LINE_HEIGHT = 21;
export const THEORY_LINE_HEIGHT = 20;

/**
 * The smallest top padding that keeps the label out of the first content line:
 * one full line (the label must not use the previous line as its band) plus the
 * label height and its gap.
 */
export function minimumTopPadding(lineHeight: number): number {
  return lineHeight + REGION_LABEL_HEIGHT + REGION_LABEL_GAP;
}

export const DEFAULT_THEORY_PADDING: FramePadding = {
  left: 10,
  top: minimumTopPadding(THEORY_LINE_HEIGHT),
  right: 12,
  bottom: 10,
};
export const DEFAULT_CODE_PADDING: FramePadding = {
  left: 12,
  top: minimumTopPadding(CODE_LINE_HEIGHT),
  right: 14,
  bottom: 6,
};
const MAX_PADDING = 240;

export function frameStorageKey(root: string): string {
  return `heron.region-frames:${root}`;
}

function clampPaddingValue(value: unknown, fallback: number): number {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.round(Math.min(MAX_PADDING, Math.max(0, value)))
    : fallback;
}

/** Keeps a stored or dragged padding finite and inside the supported range. */
export function normalizeFramePadding(
  value: Partial<FramePadding> | null | undefined,
  fallback: FramePadding,
): FramePadding {
  return {
    left: clampPaddingValue(value?.left, fallback.left),
    top: clampPaddingValue(value?.top, fallback.top),
    right: clampPaddingValue(value?.right, fallback.right),
    bottom: clampPaddingValue(value?.bottom, fallback.bottom),
  };
}

/** Parses a persisted frame store, dropping malformed entries instead of failing. */
export function parseFrameStore(raw: string | null): FrameStore {
  if (!raw) {
    return {};
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return {};
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return {};
  }
  const store: FrameStore = {};
  for (const [key, value] of Object.entries(parsed)) {
    if (!value || typeof value !== "object" || Array.isArray(value)) {
      continue;
    }
    const padding = normalizeFramePadding(value as Partial<FramePadding>, DEFAULT_THEORY_PADDING);
    // Older builds stored a top padding smaller than the label band, which let
    // the label cover the first line. Migrate it to the safe floor.
    padding.top = Math.max(padding.top, minimumTopPadding(CODE_LINE_HEIGHT));
    store[key] = padding;
  }
  return store;
}

export function unionRects(rects: RectLike[]): RectLike | null {
  let union: RectLike | null = null;
  for (const rect of rects) {
    if (rect.width <= 0 || rect.height <= 0) {
      continue;
    }
    if (!union) {
      union = { ...rect };
      continue;
    }
    const left = Math.min(union.left, rect.left);
    const top = Math.min(union.top, rect.top);
    const right = Math.max(union.right, rect.right);
    const bottom = Math.max(union.bottom, rect.bottom);
    union = { left, top, right, bottom, width: right - left, height: bottom - top };
  }
  return union;
}

function intersects(rect: RectLike, viewport: RectLike): boolean {
  return (
    rect.right > viewport.left &&
    rect.left < viewport.right &&
    rect.bottom > viewport.top &&
    rect.top < viewport.bottom
  );
}

/**
 * Expands the union of a block's fragments by its saved padding and clips the
 * result to the visible pane. A fully visible block keeps handles; a clipped
 * one is outlined only where the reader can see it.
 */
export function frameRectFor(
  fragments: RectLike[],
  padding: FramePadding,
  viewport: RectLike,
  labelWidth = 0,
): FrameRect | null {
  const union = unionRects(fragments);
  if (!union) {
    return null;
  }
  const expanded: RectLike = {
    left: union.left - padding.left,
    top: union.top - padding.top,
    right: union.right + padding.right,
    bottom: union.bottom + padding.bottom,
    width: union.width + padding.left + padding.right,
    height: union.height + padding.top + padding.bottom,
  };
  if (!intersects(expanded, viewport)) {
    return null;
  }
  const left = Math.max(expanded.left, viewport.left);
  const top = Math.max(expanded.top, viewport.top);
  const right = Math.min(expanded.right, viewport.right);
  const bottom = Math.min(expanded.bottom, viewport.bottom);
  if (right <= left || bottom <= top) {
    return null;
  }
  const clipped =
    left > expanded.left ||
    top > expanded.top ||
    right < expanded.right ||
    bottom < expanded.bottom;
  const labelTop = top + 4;
  const labelRect: RectLike = {
    left: left + 8,
    top: labelTop,
    right: left + 8 + labelWidth,
    bottom: labelTop + REGION_LABEL_HEIGHT,
    width: labelWidth,
    height: REGION_LABEL_HEIGHT,
  };
  const labelCollides = fragments.some((fragment) => intersects(labelRect, fragment));
  return {
    left,
    top,
    right,
    bottom,
    width: right - left,
    height: bottom - top,
    clipped,
    // A clipped frame's top edge is the pane edge, not the content edge: the
    // label would sit on whatever line is scrolled there.
    labelVisible: !clipped && !labelCollides && labelWidth > 0,
    labelTop,
  };
}

/** A Monaco line range measured against the browser viewport. */
export interface CodeRangeAnchor {
  start: LineAnchor;
  end: LineAnchor;
  /** Browser x of the first glyph column, excluding the line-number gutter. */
  contentLeft: number;
  /** The editor DOM node in browser coordinates. */
  editor: RectLike;
}

/** A frame around a Monaco line range, spanning the text column, not the gutter. */
export function codeFrameRect(anchor: CodeRangeAnchor, padding: FramePadding, labelWidth = 0): FrameRect | null {
  const { start: startLine, end: endLine, editor: editorRect, contentLeft } = anchor;
  const viewport: RectLike = {
    left: editorRect.left,
    top: startLine.viewportTop,
    right: editorRect.right,
    bottom: startLine.viewportBottom,
    width: editorRect.width,
    height: startLine.viewportBottom - startLine.viewportTop,
  };
  if (viewport.width <= 0 || viewport.height <= 0) {
    return null;
  }
  const left = Math.max(viewport.left + 2, contentLeft - padding.left);
  const right = viewport.right - 10;
  // The label band must clear a whole rendered line, and Monaco's line height
  // depends on font settings, so use the measured anchor height.
  const top = Math.min(startLine.top, endLine.top) - Math.max(padding.top, minimumTopPadding(startLine.height));
  const bottom = Math.max(startLine.top + startLine.height, endLine.top + endLine.height) + padding.bottom;
  return frameRectFor(
    [{ left, top, right, bottom, width: right - left, height: bottom - top }],
    { left: 0, top: 0, right: 0, bottom: 0 },
    viewport,
    labelWidth,
  );
}

/**
 * Spreads one anchor per link along a frame edge. Links arrive sorted by their
 * code position so the curves do not cross each other.
 */
export function distributeAnchorYs(top: number, bottom: number, count: number): number[] {
  if (count <= 0) {
    return [];
  }
  const height = bottom - top;
  const inset = Math.min(12, Math.max(0, height / 2 - 1));
  if (count === 1 || height <= inset * 2) {
    return Array.from({ length: count }, () => top + height / 2);
  }
  const usable = height - inset * 2;
  return Array.from(
    { length: count },
    (_, index) => top + inset + (usable * (index + 1)) / (count + 1),
  );
}

export type FrameCorner = "nw" | "ne" | "sw" | "se";

export function resizePadding(
  padding: FramePadding,
  corner: FrameCorner,
  dx: number,
  dy: number,
): FramePadding {
  const resized = normalizeFramePadding(
    {
      left: corner === "nw" || corner === "sw" ? padding.left - dx : padding.left,
      right: corner === "ne" || corner === "se" ? padding.right + dx : padding.right,
      top: corner === "nw" || corner === "ne" ? padding.top - dy : padding.top,
      bottom: corner === "sw" || corner === "se" ? padding.bottom + dy : padding.bottom,
    },
    padding,
  );
  // A drag of the top edge may not shrink the label band below its floor.
  if (corner === "nw" || corner === "ne") {
    resized.top = Math.max(resized.top, minimumTopPadding(CODE_LINE_HEIGHT));
  }
  return resized;
}
