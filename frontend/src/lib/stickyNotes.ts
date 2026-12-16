export type StickyPane = "paper" | "code";

/** A note placed freely on the paper or code scroller, in that scroller's content coordinates. */
export interface StickyPosition {
  pane: StickyPane;
  x: number;
  y: number;
  width: number;
}

/** A standalone sticky note not owned by a theory region or a code link. */
export interface FreeSticky {
  id: string;
  text: string;
  pane: StickyPane;
  x: number;
  y: number;
  width: number;
  color: number;
}

export const FREE_STICKY_LIMIT = 4096;

const isPane = (value: unknown): value is StickyPane => value === "paper" || value === "code";
const finite = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const clampWidth = (width: number) => Math.min(360, Math.max(120, width));

export function readStickyPositions(raw: unknown): Map<string, StickyPosition> {
  const result = new Map<string, StickyPosition>();
  if (!Array.isArray(raw)) return result;
  for (const entry of raw) {
    if (!Array.isArray(entry) || typeof entry[0] !== "string" || !entry[0] || entry[0].length > 512) continue;
    const value = entry[1] as Partial<StickyPosition> | null;
    if (!value || !isPane(value.pane) || !finite(value.x) || !finite(value.y) || !finite(value.width)) continue;
    result.set(entry[0], {
      pane: value.pane,
      x: value.x,
      y: value.y,
      width: clampWidth(value.width),
    });
  }
  return result;
}

export function readFreeStickies(raw: unknown): FreeSticky[] {
  if (!Array.isArray(raw)) return [];
  const result: FreeSticky[] = [];
  const seen = new Set<string>();
  for (const entry of raw) {
    if (!entry || typeof entry !== "object") continue;
    const value = entry as Partial<FreeSticky>;
    if (typeof value.id !== "string" || !value.id || value.id.length > 128 || seen.has(value.id)) continue;
    if (typeof value.text !== "string" || !isPane(value.pane) ||
        !finite(value.x) || !finite(value.y) || !finite(value.width)) continue;
    if (!finite(value.color)) continue;
    seen.add(value.id);
    result.push({
      id: value.id,
      text: value.text.slice(0, FREE_STICKY_LIMIT),
      pane: value.pane,
      x: value.x,
      y: value.y,
      width: clampWidth(value.width),
      color: Math.abs(Math.trunc(value.color)) % 5,
    });
  }
  return result;
}
