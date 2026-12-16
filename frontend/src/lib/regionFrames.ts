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
  /** The content block extends beyond the visible pane. Handles stay at the clipped edge. */
  clipped: boolean;
}

export interface FrameStore {
  [key: string]: FramePadding;
}

// Prose has paragraph margins. Adjacent code ranges share a line boundary.
export const DEFAULT_THEORY_PADDING: FramePadding = { left: 10, top: 18, right: 12, bottom: 10 };
export const DEFAULT_CODE_PADDING: FramePadding = { left: 12, top: 0, right: 14, bottom: 0 };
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
  return {
    left,
    top,
    right,
    bottom,
    width: right - left,
    height: bottom - top,
    clipped:
      left > expanded.left ||
      top > expanded.top ||
      right < expanded.right ||
      bottom < expanded.bottom,
  };
}

/** A multiline excerpt is continuous text, while the user drew a rectangle.
 * Store its horizontal extent in font units from the text origin, like other
 * project-local frame preferences. It survives linking or unlinking by anchor. */
export interface SourceCrop {from:number;to:number}
export function measureCrop(
  range:Pick<CodeRangeAnchor,"contentLeft"|"textOrigin"|"em">,
  box:{left:number;right:number},
):SourceCrop|undefined {
  const {textOrigin,em,contentLeft}=range;
  if (!em || textOrigin==null) return;
  const left=Math.max(contentLeft,box.left);
  if (box.right-left<4) return;
  return {from:Math.max(0,(left-textOrigin)/em),to:(box.right-textOrigin)/em};
}
export function parseCrops(raw:string|null) {
  const result=new Map<string,SourceCrop>();
  if (!raw) return result;
  try {
    for (const [key,crop] of Object.entries(JSON.parse(raw) as Record<string,SourceCrop>)) {
      if (crop && Number.isFinite(crop.from) && Number.isFinite(crop.to) &&
          crop.from>=0 && crop.from<crop.to && crop.to<1_000_000) result.set(key,{from:crop.from,to:crop.to});
    }
  } catch { /* Invalid local display state must not hide the text anchor. */ }
  return result;
}

/** A Monaco line range measured against the browser viewport. */
export interface CodeRangeAnchor {
  /** Client X of column one before the horizontal viewport clip. */
  textOrigin?:number;
  em?:number;
  /** Optional client coordinates for a single symbol. */
  span?: { left: number; right: number };
  start: LineAnchor;
  end: LineAnchor;
  /** Browser x of the first glyph column, excluding the line-number gutter. */
  contentLeft: number;
  /** Browser x of the first line number when the editor provides a glyph margin. */
  lineNumbersLeft?: number;
  /** The editor DOM node in browser coordinates. */
  editor: RectLike;
}

/** Keep the bracket, handles and connector to the left of the line numbers. */
export function codeFrameRect(anchor: CodeRangeAnchor, padding: FramePadding, crop?:SourceCrop): FrameRect | null {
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
  if (crop && anchor.em && anchor.textOrigin!=null && !anchor.span) {
    const left=anchor.textOrigin+crop.from*anchor.em;
    const right=anchor.textOrigin+crop.to*anchor.em;
    const top=Math.min(startLine.top,endLine.top), bottom=Math.max(startLine.top+startLine.height,endLine.top+endLine.height);
    const limit=viewport.right-10;
    return frameRectFor([{left,right,top,bottom,width:right-left,height:bottom-top}],
      {left:0,top:0,right:0,bottom:0},{...viewport,left:contentLeft,right:limit,width:limit-contentLeft});
  }
  const left = anchor.span ? Math.max(contentLeft, anchor.span.left - 3) :
    Math.max(viewport.left + 2, anchor.lineNumbersLeft === undefined
    ? contentLeft - padding.left
    : anchor.lineNumbersLeft - Math.max(8, padding.left));
  // The default reaches the scrollbar. Moving the right grip inward leaves a gutter.
  const inset = Math.max(0, DEFAULT_CODE_PADDING.right - padding.right);
  const right = anchor.span ? Math.min(viewport.right - 10, anchor.span.right + 3) : viewport.right - 10 - inset;
  if (right <= left) return null;
  const top = Math.min(startLine.top, endLine.top) - padding.top;
  const bottom = Math.max(startLine.top + startLine.height, endLine.top + endLine.height) + padding.bottom;
  return frameRectFor(
    [{ left, top, right, bottom, width: right - left, height: bottom - top }],
    { left: 0, top: 0, right: 0, bottom: 0 },
    viewport,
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
  return normalizeFramePadding(
    {
      left: corner === "nw" || corner === "sw" ? padding.left - dx : padding.left,
      right: corner === "ne" || corner === "se" ? padding.right + dx : padding.right,
      top: corner === "nw" || corner === "ne" ? padding.top - dy : padding.top,
      bottom: corner === "sw" || corner === "se" ? padding.bottom + dy : padding.bottom,
    },
    padding,
  );
}
