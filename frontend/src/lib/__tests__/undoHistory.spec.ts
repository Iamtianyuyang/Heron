import { describe, expect, it } from "vitest";
import { pushUndo } from "../undoHistory";

describe("pushUndo", () => {
  it("appends in order", () => {
    expect(pushUndo([1, 2], 3)).toEqual([1, 2, 3]);
  });

  it("keeps only the newest entries up to the limit", () => {
    expect(pushUndo([1, 2, 3], 4, 3)).toEqual([2, 3, 4]);
    expect(pushUndo([], 1, 1)).toEqual([1]);
    expect(pushUndo([9], 10, 1)).toEqual([10]);
  });
});
