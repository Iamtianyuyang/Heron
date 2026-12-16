import { describe, expect, it } from "vitest";
import {
  memoryCandidates,
  mergeCodeCandidates,
  suggestCodeCandidates,
  type CandidateFile,
} from "../candidates";
import type { CodeLocation } from "../../../lib/types";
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

  it("excludes test files from implementation candidates", () => {
    const tests = parsePythonModule(
      [
        "def forward_process_adds_gaussian_noise():",
        '    """Forward process test."""',
        "    pass",
      ].join("\n"),
    );
    const candidates = suggestCodeCandidates(
      "forward process adds gaussian noise",
      [...files, { path: "code/tests/test_diffusion.py", module: tests }],
    );
    expect(candidates.some((item) => item.path.includes("tests/"))).toBe(
      false,
    );
  });

  it("prefers a passage-shaped docstring match over a single name term", () => {
    const named = parsePythonModule(
      ["def process(x):", '    """Run."""', "    return x"].join("\n"),
    );
    const passage = parsePythonModule(
      [
        "def run_pipeline(x):",
        '    """The forward process adds gaussian noise to each sample."""',
        "    return x",
      ].join("\n"),
    );
    const candidates = suggestCodeCandidates(
      "The forward process adds Gaussian noise to each sample",
      [
        { path: "code/named.py", module: named },
        { path: "code/passage.py", module: passage },
      ],
    );
    expect(candidates[0].symbol).toBe("run_pipeline");
  });

  it("prefers a function over a method on equal scores", () => {
    const source = [
      "class MultiHeadedAttention:",
      "    def forward(self, x):",
      "        return x",
      "",
      "def attention(q):",
      "    return q",
    ].join("\n");
    const candidates = suggestCodeCandidates("attention", [
      { path: "code/attn.py", module: parsePythonModule(source) },
    ]);
    expect(candidates[0].symbol).toBe("attention");
    expect(candidates[0].isMethod).toBe(false);
  });

  it("honors the limit and orders deterministically", () => {
    const selection = "noise schedule reverse transitions training denoising";
    const top = suggestCodeCandidates(selection, files, 1);
    expect(top).toHaveLength(1);
    const pair = suggestCodeCandidates(selection, files, 2);
    expect(pair[0].score).toBeGreaterThanOrEqual(pair[1].score);
  });
});

describe("codebase-memory-mcp candidates", () => {
  it("normalizes external locations and keeps them before local fallbacks", () => {
    const locations: CodeLocation[] = [
      {
        path: "code/mha.py",
        startLine: 83,
        endLine: 130,
        symbol: "forward",
        kind: "method",
        reason: "codebase-memory-mcp · 图检索 · Method",
        score: 99,
      },
      {
        path: "",
        startLine: 1,
        endLine: 1,
        symbol: "bad",
        kind: "function",
        reason: "",
        score: 1,
      },
    ];
    const remote = memoryCandidates(locations);
    expect(remote).toEqual([
      {
        path: "code/mha.py",
        start: 83,
        end: 130,
        symbol: "forward",
        score: 99,
        isMethod: true,
        reason: "codebase-memory-mcp · 图检索 · Method",
      },
    ]);
    const local = suggestCodeCandidates("noise schedule", files, 5);
    const merged = mergeCodeCandidates(remote, local, 5);
    expect(merged[0].path).toBe("code/mha.py");
    expect(merged.length).toBeLessThanOrEqual(5);
    expect(merged.slice(1).every((item) => item.path !== "code/mha.py")).toBe(true);
  });

  it("deduplicates overlapping ranges and respects the limit", () => {
    const remote = memoryCandidates([
      {
        path: "code/diffusion.py",
        startLine: 3,
        endLine: 6,
        symbol: "noise_schedule",
        kind: "function",
        reason: "codebase-memory-mcp",
        score: 10,
      },
    ]);
    const local = suggestCodeCandidates("noise schedule", files, 5);
    const merged = mergeCodeCandidates(remote, local, 5);
    expect(
      merged.filter(
        (candidate) =>
          candidate.path === "code/diffusion.py" &&
          candidate.symbol === "noise_schedule",
      ),
    ).toHaveLength(1);
    expect(mergeCodeCandidates(remote, local, 1)).toHaveLength(1);
  });
});
