export interface RectLike {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export type EdgeSide = "above" | "below";

const REGION_GUTTER = 20;

export interface AnchorPoint {
  x: number;
  y: number;
  visible: boolean;
  side: EdgeSide | null;
}

/**
 * A Monaco line measured against the browser viewport. `top` is the line's
 * viewport y coordinate, already offset from the editor's DOM node.
 */
export interface LineAnchor {
  top: number;
  left: number;
  height: number;
  visible: boolean;
  side: EdgeSide | null;
  viewportTop: number;
  viewportBottom: number;
}

export interface ConnectorLink {
  id: string;
  regionId: string;
  tone: number;
  codePath: string;
  start: number;
  end: number;
  active: boolean;
}

export interface PlannedPath extends ConnectorLink {
  d: string;
}

export interface EdgeHint {
  side: EdgeSide;
  /** Every tone aggregated in this direction, deduplicated and sorted. */
  tones: number[];
  regionIds: string[];
  linkIds: string[];
}

export interface ConnectorPlan {
  paths: PlannedPath[];
  theoryHints: EdgeHint[];
  codeHints: EdgeHint[];
  missing: string[];
}

const ANCHOR_INSET = 4;

function clamp(value: number, min: number, max: number): number {
  if (max < min) {
    return (min + max) / 2;
  }
  return Math.min(Math.max(value, min), max);
}

function centerOf(rect: RectLike): number {
  return (rect.top + rect.bottom) / 2;
}

/**
 * Picks the region fragment nearest the middle of the theory viewport. The
 * anchor sits in the theory pane's right gutter so a connector never crosses
 * prose; a fragment that reaches the gutter keeps its own right edge. When no
 * fragment is visible the anchor is placed at the nearest viewport edge so the
 * UI can render an offscreen hint instead of a misleading line.
 */
export function pickRegionAnchor(
  fragments: RectLike[],
  viewport: RectLike,
  edgeX: number,
): AnchorPoint | null {
  if (fragments.length === 0) {
    return null;
  }
  const fallbackX = Math.min(edgeX, viewport.right - 1);
  const visible = fragments.filter(
    (fragment) =>
      fragment.height > 0 &&
      fragment.bottom > viewport.top &&
      fragment.top < viewport.bottom,
  );
  if (visible.length > 0) {
    const middle = viewport.top + viewport.height / 2;
    const nearest = visible.reduce((best, candidate) =>
      Math.abs(centerOf(candidate) - middle) < Math.abs(centerOf(best) - middle)
        ? candidate
        : best,
    );
    return {
      x: clamp(nearest.right - 2, viewport.right - REGION_GUTTER, viewport.right - 1),
      y: clamp(
        centerOf(nearest),
        viewport.top + ANCHOR_INSET,
        viewport.bottom - ANCHOR_INSET,
      ),
      visible: true,
      side: null,
    };
  }

  let above = Number.NEGATIVE_INFINITY;
  let below = Number.NEGATIVE_INFINITY;
  for (const fragment of fragments) {
    if (fragment.bottom <= viewport.top) {
      above = Math.max(above, viewport.top - fragment.bottom);
    }
    if (fragment.top >= viewport.bottom) {
      below = Math.max(below, fragment.top - viewport.bottom);
    }
  }
  const side: EdgeSide =
    above === Number.NEGATIVE_INFINITY
      ? "below"
      : below === Number.NEGATIVE_INFINITY
        ? "above"
        : above <= below
          ? "above"
          : "below";
  return {
    x: fallbackX,
    y:
      side === "above"
        ? viewport.top + ANCHOR_INSET * 2
        : viewport.bottom - ANCHOR_INSET * 2,
    visible: false,
    side,
  };
}

export function codeAnchor(line: LineAnchor, x: number): AnchorPoint {
  const y = line.visible
    ? clamp(
        line.top + line.height / 2,
        line.viewportTop + ANCHOR_INSET,
        line.viewportBottom - ANCHOR_INSET,
      )
    : line.side === "above"
      ? line.viewportTop + ANCHOR_INSET * 2
      : line.viewportBottom - ANCHOR_INSET * 2;
  return { x, y, visible: line.visible, side: line.side };
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}

/**
 * A horizontal-tangent cubic that leaves the theory region, travels through
 * the dedicated rail and enters the code line. Both endpoints are clamped out
 * of the rail so the curve never crosses either pane's text.
 */
export function connectorPath(
  from: AnchorPoint,
  to: AnchorPoint,
  railLeft: number,
  railRight: number,
): string {
  const fromX = Math.min(from.x, railLeft - 1);
  const toX = Math.max(to.x, railRight + 1);
  const railWidth = railRight - railLeft;
  const first = railLeft + railWidth * 0.32;
  const second = railLeft + railWidth * 0.68;
  return [
    `M ${round(fromX)} ${round(from.y)}`,
    `C ${round(first)} ${round(from.y)}`,
    `${round(second)} ${round(to.y)}`,
    `${round(toX)} ${round(to.y)}`,
  ].join(" ");
}

function addHint(
  hints: EdgeHint[],
  side: EdgeSide,
  link: ConnectorLink,
  key: "regionIds" | "linkIds",
): void {
  const existing = hints.find((hint) => hint.side === side);
  const value = key === "regionIds" ? link.regionId : link.id;
  if (existing) {
    if (!existing[key].includes(value)) {
      existing[key].push(value);
    }
    if (!existing.tones.includes(link.tone)) {
      existing.tones.push(link.tone);
      // Sorted so the marker never depends on traversal order.
      existing.tones.sort((a, b) => a - b);
    }
    return;
  }
  hints.push({
    side,
    tones: [link.tone],
    regionIds: key === "regionIds" ? [link.regionId] : [],
    linkIds: key === "linkIds" ? [link.id] : [],
  });
}

export function planConnectors(
  links: ConnectorLink[],
  regionAnchors: Map<string, AnchorPoint | null>,
  codeAnchors: Map<string, AnchorPoint | null>,
  railLeft: number,
  railRight: number,
  /** Optional per-link start points; a frame edge can fan out several links. */
  theoryAnchors?: Map<string, AnchorPoint | null>,
): ConnectorPlan {
  const plan: ConnectorPlan = {
    paths: [],
    theoryHints: [],
    codeHints: [],
    missing: [],
  };
  for (const link of links) {
    const region = theoryAnchors?.get(link.id) ?? regionAnchors.get(link.regionId);
    const code = codeAnchors.get(link.id);
    if (!region || !code) {
      plan.missing.push(link.id);
      continue;
    }
    if (region.visible && code.visible) {
      plan.paths.push({
        ...link,
        d: connectorPath(region, code, railLeft, railRight),
      });
      continue;
    }
    if (!region.visible) {
      addHint(plan.theoryHints, region.side ?? "below", link, "regionIds");
    }
    if (!code.visible) {
      addHint(plan.codeHints, code.side ?? "below", link, "linkIds");
    }
  }
  return plan;
}
