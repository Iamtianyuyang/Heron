import { expect, it } from "vitest";
import { readFreeStickies, readStickyPositions } from "../stickyNotes";

it("keeps valid sticky positions on paper and code and rejects malformed entries", () => {
  const positions = readStickyPositions([
    ["reg_a", { pane: "paper", x: 120, y: 340, width: 200 }],
    ["link-note:lnk_1", { pane: "code", x: 44, y: 808, width: 999 }],
    ["bad-pane", { pane: "sidebar", x: 1, y: 2, width: 100 }],
    ["bad-number", { pane: "paper", x: 1, y: Infinity, width: 100 }],
    ["", { pane: "paper", x: 1, y: 2, width: 100 }],
  ]);
  expect([...positions.keys()]).toEqual(["reg_a", "link-note:lnk_1"]);
  expect(positions.get("reg_a")).toEqual({ pane: "paper", x: 120, y: 340, width: 200 });
  expect(positions.get("link-note:lnk_1")?.width).toBe(360);
});

it("normalizes standalone sticky notes and ignores duplicates or oversized text", () => {
  const notes = readFreeStickies([
    { id: "s1", text: "第一张", pane: "code", x: 16, y: 80, width: 60, color: 7 },
    { id: "s1", text: "重复", pane: "paper", x: 1, y: 2, width: 160, color: 0 },
    { id: "s2", text: "x".repeat(5000), pane: "paper", x: 1, y: 2, width: 180, color: -2 },
    { id: "s3", text: 42, pane: "paper", x: 1, y: 2, width: 180, color: 0 },
  ]);
  expect(notes).toHaveLength(2);
  expect(notes[0]).toMatchObject({ id: "s1", text: "第一张", pane: "code", width: 120, color: 2 });
  expect(notes[1].text.length).toBe(4096);
  expect(notes[1].color).toBe(2);
});
