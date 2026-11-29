import { describe, expect, it } from "vitest";
import { candidateTerms, suggestCodeCandidates, type CandidateFile } from "../candidates";
import { parsePythonModule } from "../python";

const diffusers = parsePythonModule(
  [
    '"""Diffusion training helpers."""',
    "",
    "def noise_schedule(steps: int) -> list[float]:",
    '    """Cosine noise schedule over training steps."""',
    "    return []",
    "",
    "def train_step(model, batch):",
    '    """One denoising loss step for the diffusion model."""',
    "    return model(batch)",
    "",
    "def _hidden_helper():",
    '    """Internal denoising helper."""',
    "    return None",
  ].join("\n"),
);

const sampler = parsePythonModule(
  [
    '"""Reverse sampling from Gaussian noise."""',
    "",
    "def sample_reverse(noise, timesteps):",
    '    """Apply the learned reverse transitions to Gaussian noise."""',
    "    return noise",
  ].join("\n"),
);

const files: CandidateFile[] = [
  { path: "code/diffusion.py", module: diffusers },
  { path: "code/sampler.py", module: sampler },
];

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
});

describe("suggestCodeCandidates", () => {
  it("ranks the function whose name matches the selection first", () => {
    const candidates = suggestCodeCandidates(
      "Cosine noise schedule over training steps",
      files,
    );
    expect(candidates[0].symbol).toBe("noise_schedule");
    expect(candidates[0].path).toBe("code/diffusion.py");
    expect(candidates[0].reason).toContain("名称");
    expect(candidates[0].start).toBe(3);
    expect(candidates[0].end).toBeGreaterThanOrEqual(3);
  });

  it("keeps a docstring-only match with a lower score", () => {
    const candidates = suggestCodeCandidates(
      "learned reverse transitions from Gaussian noise",
      files,
    );
    expect(candidates[0].symbol).toBe("sample_reverse");
    const all = suggestCodeCandidates(
      "learned reverse transitions from Gaussian noise",
      files,
    );
    expect(all.every((item) => item.symbol !== "_hidden_helper")).toBe(true);
  });

  it("returns nothing when the selection has no usable terms", () => {
    expect(suggestCodeCandidates("ε = 1 − ᾱ", files)).toEqual([]);
  });

  it("honors the limit and orders deterministically", () => {
    const selection = "noise schedule reverse transitions training denoising";
    const top = suggestCodeCandidates(selection, files, 1);
    expect(top).toHaveLength(1);
    const pair = suggestCodeCandidates(selection, files, 2);
    expect(pair[0].score).toBeGreaterThanOrEqual(pair[1].score);
  });
});
