import { describe, expect, it } from "vitest";
import {
  codeAnchor,
  connectorPath,
  pickRegionAnchor,
  planConnectors,
  type AnchorPoint,
  type ConnectorLink,
  type LineAnchor,
  type RectLike,
} from "../connectorGeometry";

function rect(
  left: number,
  top: number,
  width: number,
  height: number,
): RectLike {
  return {
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
  };
}

function link(id: string, regionId = "region-1", tone = 2): ConnectorLink {
  return {
    id,
    regionId,
    tone,
    codePath: "code/ddpm.py",
    start: 10,
    end: 12,
    active: false,
  };
}

function visible(x: number, y: number): AnchorPoint {
  return { x, y, visible: true, side: null };
}

describe("pickRegionAnchor", () => {
  it("uses the visible fragment nearest the viewport center", () => {
    const anchor = pickRegionAnchor(
      [rect(120, 80, 60, 24), rect(120, 420, 60, 24)],
      rect(100, 0, 300, 800),
      398,
    );
    expect(anchor).toMatchObject({ visible: true, side: null, x: 380, y: 432 });
  });

  it("keeps a partially visible fragment inside the viewport", () => {
    const anchor = pickRegionAnchor(
      [rect(120, -80, 60, 100)],
      rect(100, 0, 300, 800),
      398,
    );
    expect(anchor).toMatchObject({ visible: true, x: 380, y: 4 });
  });

  it("reports an offscreen region above the viewport", () => {
    const anchor = pickRegionAnchor(
      [rect(120, -200, 60, 24)],
      rect(100, 0, 300, 800),
      398,
    );
    expect(anchor).toMatchObject({ visible: false, side: "above", x: 398 });
  });

  it("reports an offscreen region below the viewport", () => {
    const anchor = pickRegionAnchor(
      [rect(120, 1000, 60, 24)],
      rect(100, 0, 300, 800),
      398,
    );
    expect(anchor).toMatchObject({ visible: false, side: "below" });
  });

  it("returns null when the region has no rendered fragment", () => {
    expect(pickRegionAnchor([], rect(100, 0, 300, 800), 398)).toBeNull();
  });
});

describe("codeAnchor", () => {
  function line(overrides: Partial<LineAnchor> = {}): LineAnchor {
    return {
      top: 210,
      left: 40,
      height: 20,
      visible: true,
      side: null,
      viewportTop: 200,
      viewportBottom: 700,
      ...overrides,
    };
  }

  it("centers the anchor on a visible line", () => {
    expect(codeAnchor(line(), 940)).toEqual({
      x: 940,
      y: 220,
      visible: true,
      side: null,
    });
  });

  it("tracks a scroll change by moving the anchor with the line", () => {
    const before = codeAnchor(line({ top: 210, viewportTop: 0 }), 940);
    const after = codeAnchor(line({ top: 150, viewportTop: 0 }), 940);
    expect(before.y - after.y).toBe(60);
  });

  it("reports a line above the editor viewport", () => {
    const anchor = codeAnchor(
      line({ top: 150, visible: false, side: "above" }),
      940,
    );
    expect(anchor).toMatchObject({ visible: false, side: "above", y: 208 });
  });

  it("reports a line below the editor viewport", () => {
    const anchor = codeAnchor(
      line({ top: 900, visible: false, side: "below" }),
      940,
    );
    expect(anchor).toMatchObject({ visible: false, side: "below", y: 692 });
  });
});

describe("connectorPath", () => {
  it("keeps both control points inside the rail", () => {
    const d = connectorPath(visible(180, 120), visible(260, 300), 200, 240);
    expect(d).toBe("M 180 120 C 212.8 120 227.2 300 260 300");
  });

  it("clamps endpoints out of the rail", () => {
    const d = connectorPath(visible(220, 120), visible(230, 300), 200, 240);
    expect(d.startsWith("M 199 120")).toBe(true);
    expect(d.endsWith("241 300")).toBe(true);
  });
});

describe("planConnectors", () => {
  it("plans one line per link for a region linked to many code ranges", () => {
    const regionAnchors = new Map([["region-1", visible(180, 100)]]);
    const codeAnchors = new Map([
      ["link-a", visible(260, 220)],
      ["link-b", visible(260, 380)],
    ]);
    const plan = planConnectors(
      [link("link-a"), link("link-b")],
      regionAnchors,
      codeAnchors,
      200,
      240,
    );
    expect(plan.paths).toHaveLength(2);
    expect(plan.paths.map((path) => path.d.split(" ")[1])).toEqual(["180", "180"]);
    expect(plan.paths.map((path) => path.id)).toEqual(["link-a", "link-b"]);
    expect(plan.theoryHints).toEqual([]);
    expect(plan.codeHints).toEqual([]);
  });

  it("hides the line and shows a theory edge hint when the region is offscreen", () => {
    const regionAnchors = new Map([
      ["region-1", { ...visible(200, 8), visible: false, side: "above" as const }],
    ]);
    const plan = planConnectors(
      [link("link-a")],
      regionAnchors,
      new Map([["link-a", visible(260, 220)]]),
      200,
      240,
    );
    expect(plan.paths).toEqual([]);
    expect(plan.theoryHints).toEqual([
      { side: "above", tones: [2], regionIds: ["region-1"], linkIds: [] },
    ]);
    expect(plan.codeHints).toEqual([]);
  });

  it("hides the line and shows a code edge hint when the code range is offscreen", () => {
    const plan = planConnectors(
      [link("link-a")],
      new Map([["region-1", visible(180, 100)]]),
      new Map([
        ["link-a", { ...visible(260, 692), visible: false, side: "below" as const }],
      ]),
      200,
      240,
    );
    expect(plan.paths).toEqual([]);
    expect(plan.theoryHints).toEqual([]);
    expect(plan.codeHints).toEqual([
      { side: "below", tones: [2], regionIds: [], linkIds: ["link-a"] },
    ]);
  });

  it("groups several offscreen links into one edge hint", () => {
    const plan = planConnectors(
      [link("link-a"), link("link-b")],
      new Map([["region-1", visible(180, 100)]]),
      new Map([
        ["link-a", { ...visible(260, 8), visible: false, side: "above" as const }],
        ["link-b", { ...visible(260, 8), visible: false, side: "above" as const }],
      ]),
      200,
      240,
    );
    expect(plan.codeHints).toEqual([
      { side: "above", tones: [2], regionIds: [], linkIds: ["link-a", "link-b"] },
    ]);
  });

  it("keeps a mixed edge hint's tone set independent of link order", () => {
    const regionAnchors = new Map([["region-1", visible(180, 100)]]);
    const codeAnchors = new Map([
      ["link-a", { ...visible(260, 8), visible: false, side: "above" as const }],
      ["link-b", { ...visible(260, 8), visible: false, side: "above" as const }],
    ]);
    const forward = planConnectors(
      [link("link-a"), link("link-b", "region-1", 5)],
      regionAnchors,
      codeAnchors,
      200,
      240,
    );
    const reverse = planConnectors(
      [link("link-b", "region-1", 5), link("link-a")],
      regionAnchors,
      codeAnchors,
      200,
      240,
    );
    expect(forward.codeHints[0].tones).toEqual([2, 5]);
    expect(reverse.codeHints[0].tones).toEqual([2, 5]);
  });

  it("reports links without measurable anchors", () => {
    const plan = planConnectors(
      [link("link-a")],
      new Map(),
      new Map(),
      200,
      240,
    );
    expect(plan.missing).toEqual(["link-a"]);
    expect(plan.paths).toEqual([]);
  });
});
