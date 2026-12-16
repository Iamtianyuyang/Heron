import { describe, expect, it } from "vitest";
import {
  codeAnchor,
  connectorPath,
  railHintGaps,
  wireAtMargin,
  pickRegionAnchor,
  planConnectors,
  type AnchorPoint,
  type ConnectorLink,
  type LineAnchor,
  type RectLike,
} from "../connectorGeometry";

describe("vertical controls in the divider",()=>{
  it("keeps a clear arrow in place and moves the file button past the crossing",()=>{
    expect(railHintGaps(2,900,[[36,66]])).toEqual([0,34]);
    expect(railHintGaps(2,900,[[45,51],[34,46],[61,68]])).toEqual([0,36]);
    expect(railHintGaps(1,900,[[20,40]])).toEqual([40]);
  });

  it("keeps the rail reachable in a very short pane or a dense fan",()=>{
    expect(railHintGaps(2,94,[[30,50]])).toEqual([0,0]);
    expect(railHintGaps(3,850,[[2,840]])).toEqual([0,0,0]);
    expect(railHintGaps(0,850,[[0,10]])).toEqual([]);
  });

  it("keeps three controls clear when the wire crosses just below the top third",()=>{
    expect(railHintGaps(3,530,[[54.1183,168.3852]])).toEqual([0,137,0]);
  });
});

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

  it("turns in the divider, not through the formula or identifier", () => {
    const letter = {...visible(24,50), inline:{top:45,bottom:55}};
    const name = {...visible(480,210), inline:{top:200,bottom:220}};
    const d = connectorPath(letter,name,200,240);
    expect(d).toBe("M 24 50 Q 27 50 28 52.5 T 33 55 L 170 55 C 212.8 55 227.2 200 270 200 L 471 200 Q 475 200 476 205 T 480 210");
    expect(connectorPath({...letter,x:185},name,200,240)).toContain("M 185 50 C 212.8 50 227.2 200");
    const reversed = connectorPath({...letter,y:350,inline:{top:346,bottom:354}},name,200,240);
    expect(reversed).toContain("L 170 346 C 212.8 346 227.2 220 270 220 L 471 220");
    expect(connectorPath({...letter,inline:{top:25,bottom:90}},visible(480,210),200,240)).not.toContain("Q");
  });

  it("reserves the interval occupied by a block curve at the number column", () => {
    const from=visible(100,100), to=visible(300,300);
    expect(wireAtMargin(from,to,220,240,50,8)).toBeUndefined();
    const [a,b]=wireAtMargin(from,to,220,240,185,12)!;
    expect(a).toBeGreaterThan(100);
    expect(b).toBeGreaterThan(a);
    expect(b).toBeLessThan(300);
    const letter={...visible(65,80),inline:{top:76,bottom:84}};
    expect(wireAtMargin(letter,to,220,240,155,10)).toEqual([84,84]);
    expect(wireAtMargin(letter,visible(300,20),220,240,155,10)).toEqual([76,76]);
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
