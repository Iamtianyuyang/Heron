import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { exampleFiles, startVite } from "./helpers.mjs";

let server;
let slugify;
let headingSlugs;
let markdownTitle;

before(async () => {
  server = await startVite();
  ({ slugify, headingSlugs, markdownTitle } = await server.ssrLoadModule(
    "/src/features/algorithms/markdown.ts",
  ));
});

after(async () => {
  await server?.close();
});

test("matches GitHub-style heading slugs used by the indexer", () => {
  assert.equal(slugify("Spatial Discretization"), "spatial-discretization");
  assert.equal(slugify("A, B & C"), "a-b--c");
  assert.equal(slugify(" 扩散 过程 "), "扩散-过程");
});

test("collects headings from the real DDPM theory document", () => {
  const slugs = headingSlugs(exampleFiles().get("theory/ddpm.md"));
  for (const slug of [
    "denoising-diffusion-probabilistic-models",
    "forward-process",
    "training-objective",
    "sampling",
    "noise-schedule",
    "this-implementation",
    "validation",
  ]) {
    assert.ok(slugs.has(slug), `missing ${slug}`);
  }
});

test("returns the first level-one heading as the theory title", () => {
  assert.equal(
    markdownTitle(exampleFiles().get("theory/ddpm.md")),
    "Denoising Diffusion Probabilistic Models",
  );
  assert.equal(markdownTitle("## Only section\n"), "Only section");
  assert.equal(markdownTitle("no headings"), null);
});
