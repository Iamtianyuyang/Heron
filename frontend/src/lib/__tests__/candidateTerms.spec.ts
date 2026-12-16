import { describe, expect, it } from "vitest";
import { candidateTerms } from "../candidateTerms";

describe("candidateTerms", () => {
  it("splits identifiers and drops stopwords and short words", () => {
    expect(candidateTerms("The noiseSchedule is over x0")).toEqual([
      "noise",
      "schedule",
    ]);
  });

  it("skips CJK-only text", () => {
    expect(candidateTerms("前向过程加入高斯噪声")).toEqual([]);
  });

  it("folds simple plurals", () => {
    expect(candidateTerms("positional encodings and steps")).toEqual([
      "positional",
      "encoding",
      "step",
    ]);
  });
});
