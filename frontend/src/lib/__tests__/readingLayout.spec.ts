import { describe, expect, it } from "vitest";
import {
  CODE_MIN_WIDTH,
  CONNECTOR_RAIL_WIDTH,
  THEORY_MIN_WIDTH,
  canSplitReading,
  normalizedAgentWidth,
  readingContentWidth,
  theoryRatio,
} from "../readingLayout";

describe("reading layout allocation", () => {
  it("keeps the split only when both panes fit their hard minimums", () => {
    expect(canSplitReading(THEORY_MIN_WIDTH + CODE_MIN_WIDTH + CONNECTOR_RAIL_WIDTH)).toBe(true);
    expect(canSplitReading(THEORY_MIN_WIDTH + CODE_MIN_WIDTH + CONNECTOR_RAIL_WIDTH - 1)).toBe(false);
    expect(canSplitReading(0)).toBe(false);
  });

  it("never compresses theory below its hard minimum", () => {
    const available = 920;
    const ratio = theoryRatio(0.3, available);
    expect(readingContentWidth(available) * ratio).toBeGreaterThanOrEqual(THEORY_MIN_WIDTH - 0.001);
  });

  it("keeps code at its minimum when theory would take too much", () => {
    const available = 900;
    const ratio = theoryRatio(0.9, available);
    expect(readingContentWidth(available) * (1 - ratio)).toBeGreaterThanOrEqual(CODE_MIN_WIDTH - 0.001);
  });

  it("normalizes a restored Agent width against the window", () => {
    expect(normalizedAgentWidth(420, 1440)).toBe(420);
    expect(normalizedAgentWidth(420, 1000)).toBe(300);
    expect(normalizedAgentWidth(320, 2000)).toBe(420);
  });
});
