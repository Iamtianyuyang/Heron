import { expect, it } from "vitest";
import { suggestTheoryCandidates } from "../theoryCandidates";
import type { TheoryRegion } from "../types";

const anchor = { text: "", prefix: "", suffix: "", ordinal: 1, hash: "" };
function region(id: string, label: string, text: string, summary = ""): TheoryRegion {
  return { id, parentId: null, theory: { path: `theory/${id}.md`, heading: [], start: { ...anchor, text }, end: { ...anchor, text } }, kind: "definition", label, summary, source: "user", review: "confirmed", muted: false, color: 0, createdAt: "", updatedAt: "" };
}

it("ranks real theory regions and names the matching evidence", () => {
  const matches = suggestTheoryCandidates("def cosine_schedule(step) { return alpha_bar; }", [region("noise", "Cosine noise schedule", "The cosine schedule controls alpha_bar."), region("sampling", "Reverse sampling", "Sample from the learned distribution.")]);
  expect(matches).toHaveLength(1);
  expect(matches[0].region.id).toBe("noise");
  expect(matches[0].reason).toContain("cosine");
  expect(matches[0].reason).toContain("alpha");
});

it("returns no weak guesses for CJK-only code or unmatched symbols", () => {
  const regions = [region("a", "反向采样", "从高斯噪声开始")];
  expect(suggestTheoryCandidates("反向采样", regions)).toEqual([]);
  expect(suggestTheoryCandidates("xy + zz", regions)).toEqual([]);
});

it("excludes muted regions", () => {
  const muted = { ...region("a", "Noise schedule", "cosine alpha_bar"), muted: true };
  expect(suggestTheoryCandidates("cosine alpha_bar", [muted])).toEqual([]);
});
