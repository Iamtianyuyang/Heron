import type { RectLike } from "./connectorGeometry";
import type { PageArea, TheoryRange } from "./types";
import { captureRegionAnchors, quoteHash } from "./theoryAnchors";
import { paperBlockLabel } from "./regionLabels";

export interface Point { x: number; y: number }
export type Bounds = Pick<RectLike, "left" | "right" | "top" | "bottom">;
const UNIT = 1_000_000;
const clamp = (v: number, min: number, max: number) => Math.min(max, Math.max(min, v));

export function boxBetween(a: Point, b: Point, limit: Bounds): RectLike {
  const left = clamp(Math.min(a.x, b.x), limit.left, limit.right);
  const top = clamp(Math.min(a.y, b.y), limit.top, limit.bottom);
  const right = clamp(Math.max(a.x, b.x), limit.left, limit.right);
  const bottom = clamp(Math.max(a.y, b.y), limit.top, limit.bottom);
  return { left, top, right, bottom, width: right - left, height: bottom - top };
}

/** Offset by the press point, not the center of the grip. Never flip past the opposite corner. */
export function resizePoint(
  fixed: Point, handle: Point, press: Point, pointer: Point,
  outer: Bounds, axis?: "x" | "y", inner?: Bounds,
): Point {
  function move(key: "x" | "y", min: "top" | "left", max: "bottom" | "right") {
    if (axis && key !== axis) return handle[key];
    const proposed = handle[key] + pointer[key] - press[key];
    const gap = Math.min(4, Math.abs(handle[key] - fixed[key]));
    return handle[key] < fixed[key]
      ? clamp(proposed, outer[min], Math.min(fixed[key] - gap, inner?.[min] ?? Infinity))
      : clamp(proposed, Math.max(fixed[key] + gap, inner?.[max] ?? -Infinity), outer[max]);
  }
  return { x: move("x", "left", "right"), y: move("y", "top", "bottom") };
}

export function encloses(outer: Bounds, inner: Bounds, tolerance = 0) {
  return outer.left <= inner.left + tolerance && inner.right <= outer.right + tolerance &&
    outer.top <= inner.top + tolerance && inner.bottom <= outer.bottom + tolerance;
}

/** Avoid relying on DOM paint order for a child inside a larger block. */
export function innermost<T extends { rect: RectLike }>(frames: T[], point: Point): T | undefined {
  let best: T | undefined;
  for (const frame of frames) {
    const { rect } = frame;
    if (rect.left <= point.x && point.x <= rect.right && rect.top <= point.y && point.y <= rect.bottom &&
        (!best || rect.width * rect.height <= best.rect.width * best.rect.height)) best = frame;
  }
  return best;
}

/** A subscript is smaller than a normal wire port. Its underline is its handle. */
export function isGlyphBox(rect: Pick<RectLike,"width"|"height">) {
  return rect.width < 32 && rect.height < 38;
}

/**
 * The pane captures the pointer throughout a drag, so the browser cannot
 * target the button on release. Mirror .region-frame-tab's 24px hit box
 * (shorter on a single line). A visible port wins over a larger parent.
 */
export function wireDrop<T extends { rect:RectLike; portY?:number }>(
  frames:T[], point:Point, side:"left" | "right",
): T | undefined {
  const inside = innermost(frames,point);
  if (inside && isGlyphBox(inside.rect)) return inside;
  let nearest:T | undefined;
  let best = Infinity;
  for (const frame of frames) {
    const { rect } = frame;
    if (isGlyphBox(rect)) continue;
    const dx = Math.abs(point.x - rect[side]);
    const dy = Math.abs(point.y - (frame.portY ?? (rect.top + rect.bottom) / 2));
    if (dx > 12 || dy > clamp(rect.height / 4,6,12)) continue;
    const dist = dx * dx + dy * dy;
    if (dist < best || (dist === best && nearest && rect.width * rect.height < nearest.rect.width * nearest.rect.height)) {
      nearest = frame;
      best = dist;
    }
  }
  const direct = nearest ?? inside;
  if (direct) return direct;
  // A small magnetic band outside visible edges. Never override a real hit.
  best = 8;
  for (const frame of frames) {
    const { rect } = frame;
    const distance = Math.hypot(point.x - clamp(point.x, rect.left, rect.right),
      point.y - clamp(point.y, rect.top, rect.bottom));
    if (distance < best) {
      nearest = frame;
      best = distance;
    }
  }
  return nearest;
}

/** Small blocks keep their midpoint. Move nearby parent ports out of their hit targets. */
export function spreadPorts<T extends { rect: RectLike; portY?: number }>(frames: T[], side: "left" | "right") {
  const placed: Point[] = [];
  for (const frame of [...frames].sort((a, b) => a.rect.height - b.rect.height)) {
    const { top, bottom } = frame.rect;
    const x = frame.rect[side];
    const middle = (top + bottom) / 2;
    const nearby = placed.filter(p => Math.abs(p.x - x) < 24);
    const candidates = [middle, ...nearby.flatMap(p => [p.y - 26, p.y + 26])];
    const y = candidates
      .filter(y => y >= top + 12 && y <= bottom - 12 && nearby.every(p => Math.abs(p.y - y) >= 25))
      .sort((a, b) => Math.abs(a - middle) - Math.abs(b - middle))[0] ?? middle;
    frame.portY = y;
    placed.push({ x, y });
  }
}

export function pageArea(rect: RectLike, page: RectLike, number: number, digest: string): PageArea {
  const x = (v: number) => Math.round(UNIT * clamp((v - page.left) / page.width, 0, 1));
  const y = (v: number) => Math.round(UNIT * clamp((v - page.top) / page.height, 0, 1));
  return { page: number, left: x(rect.left), top: y(rect.top), right: x(rect.right), bottom: y(rect.bottom), digest };
}

export function areaRect(area: PageArea, page: RectLike): RectLike {
  const left = page.left + page.width * area.left / UNIT;
  const top = page.top + page.height * area.top / UNIT;
  const width = page.width * (area.right - area.left) / UNIT;
  const height = page.height * (area.bottom - area.top) / UNIT;
  return { left, top, width, height, right: left + width, bottom: top + height };
}

export function measureArea(reader: HTMLElement, area: PageArea) {
  const page = reader.querySelector<HTMLElement>(`.pdf-page[data-page="${area.page - 1}"]`);
  if (!page || page.closest<HTMLElement>(".pdf-reader")?.dataset.digest !== area.digest) return null;
  return areaRect(area, page.getBoundingClientRect());
}

/** Only inspect glyphs inside text runs intersecting the box, on the page being drawn. */
export function* glyphsInBox(scope: HTMLElement, rect: RectLike) {
  const walker = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT);
  const probe = document.createRange();
  function overlaps(r: DOMRect) {
    return r.width > 0 && r.height > 0 && r.right > rect.left && r.left < rect.right &&
      r.bottom > rect.top && r.top < rect.bottom;
  }
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!node.textContent?.trim() || node.parentElement?.closest("script,style,noscript,.katex-mathml,[hidden]")) continue;
    probe.selectNodeContents(node);
    if (!overlaps(probe.getBoundingClientRect())) continue;
    let offset = 0;
    for (const glyph of node.textContent) {
      const start = offset;
      offset += glyph.length;
      if (!glyph.trim()) continue;
      probe.setStart(node, start);
      probe.setEnd(node, offset);
      const r = probe.getBoundingClientRect();
      if (!overlaps(r) || r.left + r.width / 2 < rect.left || r.left + r.width / 2 > rect.right ||
          r.top + r.height / 2 < rect.top || r.top + r.height / 2 > rect.bottom) continue;
      yield { node, start, end: offset, glyph, rect: r };
    }
  }
}

function textInBox(scope: HTMLElement, rect: RectLike, exact: boolean, pdf: boolean) {
  const result = document.createRange();
  let found = false;
  let visible = "";
  let firstLine: string | undefined;
  let aligned = true;
  let row: DOMRect | undefined;
  let previous: DOMRect | undefined;
  const rows: string[] = [];
  for (const { node, start, end, glyph, rect: r } of glyphsInBox(scope, rect)) {
    if (!found) result.setStart(node, start);
    // Read a row break at a leftward return below the current baseline.
    // Superscripts and fractions within a row must not create new headings.
    if (pdf && !exact) {
      if (!row || (previous && r.top >= row.top + row.height * .6 && r.left <= previous.left + 1)) {
        if (rows.length === 1) firstLine = result.toString();
        if (row && Math.abs(row.left - r.left) > row.height) aligned = false;
        rows.push("");
        row = r;
      }
      if (rows[rows.length - 1].length < 5) rows[rows.length - 1] += glyph;
      previous = r;
    }
    result.setEnd(node, end);
    if (exact) visible += glyph;
    found = true;
  }
  // Visual neighbors in a fraction or in separate columns may be far apart
  // in the PDF text stream. Do not attach a quotation spanning unseen text.
  if (exact && found && result.toString().replace(/\s/g, "") !== visible) return null;
  return found ? { range: result, firstLine, rows: aligned ? rows : [] } : null;
}

export async function paperSelection(scope: HTMLElement, rect: RectLike, path: string, exact = false) {
  const page = scope.matches(".pdf-page");
  const digest = scope.closest<HTMLElement>(".pdf-reader")?.dataset.digest;
  if (page && !digest) throw new Error("论文还在加载，请稍后再框选");
  const area = page ? pageArea(rect, scope.getBoundingClientRect(), Number(scope.dataset.page) + 1, digest!) : undefined;
  const layer = page ? scope.querySelector<HTMLElement>(".pdf-text") : scope;
  const picked = layer && textInBox(layer, rect, exact, page);
  const root = scope.closest<HTMLElement>(".pdf-pages") ?? scope;
  const anchors = picked && captureRegionAnchors(root, picked.range);
  if (!anchors && !area) throw new Error("请框住文档中的文字或公式");
  // Scans and charts may have no text layer. Never invent a paper quotation.
  const blank = { text: "", prefix: "", suffix: "", ordinal: 1 };
  const start = anchors?.start ?? blank;
  const end = anchors?.end ?? blank;
  const [startHash, endHash] = await Promise.all([start, end].map(q => quoteHash(q.text || JSON.stringify(area))));
  const theory: TheoryRange = {
    path, heading: [], ...(area ? { area } : {}),
    start: { ...start, hash: startHash }, end: { ...end, hash: endHash },
  };
  const text = start.text.replace(/\s+/g, " ").trim();
  const label = area ? paperBlockLabel(picked?.firstLine ?? text, area.page, picked?.rows ?? [])
    : [...text].slice(0, 36).join("");
  return { theory, label };
}
