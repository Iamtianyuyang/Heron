// Re-runs the alignment baselines: local candidate recall over annotated
// paper passages. Pairs whose fixture projects are absent (clones under tmp/)
// are reported as skipped. Exits non-zero when a present pair drops below its
// recorded baseline.
import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const { parsePythonModule } = await import(
  join(root, "frontend/src/features/algorithms/python.ts")
);
const { suggestCodeCandidates } = await import(
  join(root, "frontend/src/features/algorithms/candidates.ts")
);

const pairs = JSON.parse(
  readFileSync(join(root, "scripts/align-baselines.json"), "utf8"),
);
const head = (symbol) => (symbol ?? "").split(".")[0];
let failed = false;

for (const pair of pairs) {
  const project = join(root, pair.project);
  if (!existsSync(project)) {
    console.log(`${pair.name}: skipped (missing ${pair.project})`);
    continue;
  }
  const files = pair.files.map((path) => ({
    path,
    module: parsePythonModule(readFileSync(join(project, path), "utf8")),
  }));
  let recall1 = 0;
  let recall3 = 0;
  for (const [quote, expected] of pair.annotations) {
    const picks = suggestCodeCandidates(quote, files, 3).map((p) => p.symbol);
    const hit1 = expected.includes(head(picks[0]));
    const hit3 = picks.some((name) => expected.includes(head(name)));
    if (hit1) recall1 += 1;
    if (hit3) recall3 += 1;
    const flag = hit3 ? (hit1 ? "T1" : "T3") : "--";
    console.log(
      `  ${flag}  ${quote.slice(0, 52).padEnd(54)} -> ${picks.join(", ") || "(none)"}`,
    );
  }
  const { recall1: expected1, recall3: expected3, total } = pair.baseline;
  const regression = recall1 < expected1 || recall3 < expected3;
  console.log(
    `${pair.name}: recall@1 ${recall1}/${total}, recall@3 ${recall3}/${total}` +
      (regression ? `  REGRESSION (baseline ${expected1}/${expected3})` : ""),
  );
  if (regression) failed = true;
}

process.exit(failed ? 1 : 0);
