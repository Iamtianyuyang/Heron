export const MIN_CODE_WIDTH = 420;
export const MIN_THEORY_WIDTH = 400;
export const SPLIT_HANDLE_WIDTH = 5;
export const MIN_SPLIT_WIDTH =
  MIN_CODE_WIDTH + MIN_THEORY_WIDTH + SPLIT_HANDLE_WIDTH;
export const DEFAULT_SPLIT_RATIO = 0.56;

export type EditorLayoutMode = "code" | "split" | "narrow";

export function clampSplitRatio(ratio: number, width: number): number {
  if (!Number.isFinite(ratio)) {
    return DEFAULT_SPLIT_RATIO;
  }
  const usable = Math.max(1, width - SPLIT_HANDLE_WIDTH);
  const minimum = Math.min(1, MIN_CODE_WIDTH / usable);
  const maximum = Math.max(0, 1 - MIN_THEORY_WIDTH / usable);
  if (maximum <= minimum) {
    return Math.min(1, Math.max(0, (minimum + maximum) / 2));
  }
  return Math.min(maximum, Math.max(minimum, ratio));
}

export function resolveEditorLayout(
  splitRequested: boolean,
  width: number,
): EditorLayoutMode {
  if (!splitRequested || width <= 0) {
    return "code";
  }
  return width >= MIN_SPLIT_WIDTH ? "split" : "narrow";
}

/** Monaco reports content wider than its viewport when a line overflows. */
export function hasHorizontalOverflow(
  contentWidth: number,
  viewportWidth: number,
): boolean {
  return (
    Number.isFinite(contentWidth) &&
    Number.isFinite(viewportWidth) &&
    contentWidth > viewportWidth + 1
  );
}
