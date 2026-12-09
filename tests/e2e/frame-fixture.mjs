import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

// Shared fixture for the region-frame scenarios. The disposable project is a
// copy of examples/ddpm-2d; this module adds saved regions and links so the
// split workspace has real pairs to outline. Quotes come from theory/ddpm.md,
// and every code snippet is the exact text of its stored lines.

function hash(text) {
  const normalized = text.replace(/\r\n?/g, "\n").trim().normalize("NFC");
  return `sha256:${createHash("sha256").update(normalized).digest("hex")}`;
}

function recentProjectRoot() {
  const explicit = process.env.HERON_FRAME_PROJECT;
  if (explicit) return path.resolve(explicit);
  const data = process.env.HERON_DATA_DIR;
  assert.ok(data, "HERON_FRAME_PROJECT or HERON_DATA_DIR is required");
  const config = JSON.parse(readFileSync(path.join(data, "config.json"), "utf8"));
  const root = config.recent_projects?.[0]?.root;
  assert.ok(root, "the isolated data directory must list a recent project");
  return path.resolve(root);
}

function codeLines(root) {
  return readFileSync(path.join(root, "code", "ddpm.py"), "utf8").split(/\r?\n/);
}

function codeAnchor(lines, start, end) {
  const snippet = lines.slice(start - 1, end).join("\n");
  return { start, end, snippet, hash: hash(snippet) };
}

function quoteBlock(text, indent) {
  return [
    `${indent}start:`,
    `${indent}  text: ${JSON.stringify(text)}`,
    `${indent}  prefix: ""`,
    `${indent}  suffix: ""`,
    `${indent}  ordinal: 1`,
    `${indent}  hash: ${JSON.stringify(hash(text))}`,
    `${indent}end:`,
    `${indent}  text: ${JSON.stringify(text)}`,
    `${indent}  prefix: ""`,
    `${indent}  suffix: ""`,
    `${indent}  ordinal: 1`,
    `${indent}  hash: ${JSON.stringify(hash(text))}`,
  ].join("\n");
}

export const FRAME_REGIONS = [
  {
    id: "reg_forward",
    label: "前向加噪过程",
    quote: "DDPM learns to reverse a gradual noising process.",
    kind: "objective",
    color: 0,
    review: "confirmed",
    code: { start: 142, end: 186 },
  },
  {
    id: "reg_sampling",
    label: "反向采样",
    quote: "The final step omits the noise term.",
    kind: "algorithm",
    color: 1,
    review: "confirmed",
    code: { start: 187, end: 230 },
  },
  {
    id: "reg_training",
    label: "训练目标与反向传播",
    quote:
      "This example trains the objective directly with a small multilayer perceptron, sinusoidal time features, and Adam.",
    kind: "algorithm",
    color: 2,
    review: "confirmed",
    code: { start: 105, end: 123 },
  },
  {
    id: "reg_schedule",
    label: "余弦噪声调度",
    quote: "The demo uses the cosine schedule",
    kind: "definition",
    color: 3,
    review: "confirmed",
    code: { start: 52, end: 59 },
  },
  {
    id: "reg_unbound",
    label: "实现范围说明",
    quote: "The implementation here is a compact NumPy reimplementation written for this demo.",
    kind: "caveat",
    color: 4,
    review: "confirmed",
    code: null,
  },
  {
    id: "reg_stale",
    label: "验证边界",
    quote: "Tests check schedule monotonicity",
    kind: "experiment",
    color: 5,
    review: "confirmed",
    code: { start: 1, end: 2, stale: true },
  },
  {
    id: "reg_draft",
    label: "手写梯度",
    quote: "Gradients are derived and applied by hand in NumPy.",
    kind: "derivation",
    color: 6,
    review: "draft",
    code: { start: 124, end: 141 },
  },
];

/** Writes a schema-3 registry with the regions and links above. */
export function seedRegionFrameFixture() {
  const root = recentProjectRoot();
  const relative = path.relative(path.resolve("tmp", "dev"), root);
  assert.ok(
    relative && !relative.startsWith("..") && !path.isAbsolute(relative),
    `refusing to seed ${root}`,
  );
  const theory = readFileSync(path.join(root, "theory", "ddpm.md"), "utf8");
  for (const region of FRAME_REGIONS) {
    assert.ok(theory.includes(region.quote), `missing fixture quote: ${region.quote}`);
  }
  const lines = codeLines(root);
  const regions = FRAME_REGIONS.map((region) => [
    `  - id: ${region.id}`,
    "    parent_id: null",
    "    theory:",
    "      path: theory/ddpm.md",
    "      heading: []",
    quoteBlock(region.quote, "      "),
    `    kind: ${region.kind}`,
    `    color: ${region.color}`,
    `    label: ${JSON.stringify(region.label)}`,
    '    summary: ""',
    "    source: user",
    `    review: ${region.review}`,
    "    muted: false",
  ].join("\n"));
  const links = FRAME_REGIONS.filter((region) => region.code).map((region) => {
    const code = region.code.stale
      ? { start: 1, end: 2, snippet: "THIS SNIPPET DOES NOT EXIST", hash: hash("THIS SNIPPET DOES NOT EXIST") }
      : codeAnchor(lines, region.code.start, region.code.end);
    return [
      `  - id: lnk_${region.id.replace(/^reg_/, "")}`,
      `    region_id: ${region.id}`,
      "    role: implements",
      "    theory:",
      "      path: theory/ddpm.md",
      "      heading: []",
      "      quote:",
      `        text: ${JSON.stringify(region.quote)}`,
      '        prefix: ""',
      '        suffix: ""',
      "        ordinal: 1",
      `        hash: ${JSON.stringify(hash(region.quote))}`,
      "    code:",
      "      path: code/ddpm.py",
      "      symbol: null",
      "      language: python",
      `      start: ${code.start}`,
      `      end: ${code.end}`,
      `      snippet: ${JSON.stringify(code.snippet)}`,
      `      hash: ${JSON.stringify(code.hash)}`,
      '    note: ""',
      "    source: user",
      `    review: ${region.review}`,
      "    muted: false",
    ].join("\n");
  });
  const file = [
    "schema: 3",
    "regions:",
    ...regions,
    "links:",
    ...links,
    "evidence: []",
    "",
  ].join("\n");
  writeFileSync(path.join(root, "theory", "links.yaml"), file, "utf8");
  return root;
}

export function hasRegionFrameFixture() {
  return existsSync(path.join(recentProjectRoot(), "theory", "links.yaml"));
}
