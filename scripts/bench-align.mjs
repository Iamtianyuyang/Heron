// Re-runs the alignment baselines: local candidate recall over annotated
// paper passages. Pairs whose fixture projects are absent (clones under tmp/)
// are reported as skipped. Exits non-zero when a present pair drops below its
// recorded baseline.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const repositoryRoot = resolve(import.meta.dirname, "..");
const moduleUrl = (relativePath) =>
  pathToFileURL(join(repositoryRoot, relativePath)).href;

const [{ parsePythonModule }, { suggestCodeCandidates }] = await Promise.all([
  import(moduleUrl("frontend/src/features/algorithms/python.ts")),
  import(moduleUrl("frontend/src/features/algorithms/candidates.ts")),
]);

const defaultConfigPath = join(repositoryRoot, "scripts/align-baselines.json");
const defaultReportPath = join(
  repositoryRoot,
  "tmp/dev/migration/alignment-baseline.json",
);

function parseArgs(args) {
  let configPath = defaultConfigPath;
  let reportPath = defaultReportPath;
  let native = true;
  for (let index = 0; index < args.length; index += 1) {
    const argument = args[index];
    if (argument === "--no-report") {
      reportPath = null;
      continue;
    }
    if (argument === "--no-native") {
      native = false;
      continue;
    }
    if (argument === "--config" || argument === "--report") {
      const value = args[index + 1];
      if (!value) {
        throw new Error(`${argument} requires a path`);
      }
      index += 1;
      if (argument === "--config") {
        configPath = resolve(value);
      } else {
        reportPath = resolve(value);
      }
      continue;
    }
    throw new Error(`Unknown argument: ${argument}`);
  }
  return { configPath, reportPath, native };
}

function sha256Text(value) {
  return createHash("sha256").update(value).digest("hex");
}

function displayPath(root, filePath) {
  const relativePath = relative(root, filePath);
  const portable =
    relativePath && !relativePath.startsWith("..")
      ? relativePath
      : filePath;
  return portable.split("\\").join("/");
}

function validateConfig(pairs) {
  if (!Array.isArray(pairs) || pairs.length === 0) {
    throw new Error("Alignment baseline config must contain at least one pair");
  }
  for (const pair of pairs) {
    if (
      !pair ||
      typeof pair.name !== "string" ||
      !pair.name.trim() ||
      typeof pair.project !== "string" ||
      !pair.project.trim() ||
      !Array.isArray(pair.files) ||
      pair.files.length === 0 ||
      pair.files.some((file) => typeof file !== "string" || !file.trim()) ||
      !Array.isArray(pair.annotations) ||
      pair.annotations.length === 0
    ) {
      throw new Error("Alignment baseline pair is missing project, files or annotations");
    }
    const baseline = pair.baseline;
    if (
      !baseline ||
      !Number.isInteger(baseline.recall1) ||
      !Number.isInteger(baseline.recall3) ||
      !Number.isInteger(baseline.total) ||
      baseline.total !== pair.annotations.length
    ) {
      throw new Error(
        `Alignment baseline totals do not match annotations for ${pair.name}`,
      );
    }
    for (const annotation of pair.annotations) {
      if (
        !Array.isArray(annotation) ||
        annotation.length !== 2 ||
        typeof annotation[0] !== "string" ||
        !Array.isArray(annotation[1]) ||
        annotation[1].length === 0 ||
        annotation[1].some(
          (symbol) => typeof symbol !== "string" || !symbol.trim(),
        )
      ) {
        throw new Error(`Invalid annotation in alignment baseline ${pair.name}`);
      }
    }
  }
}

const head = (symbol) => (symbol ?? "").split(".")[0];
const { configPath, reportPath, native } = parseArgs(process.argv.slice(2));
const configText = readFileSync(configPath, "utf8");
const pairs = JSON.parse(configText);
validateConfig(pairs);

const report = {
  format: "heron-alignment-baseline-v1",
  generatedAt: new Date().toISOString(),
  command: "npm run bench:align",
  engine: "legacy-typescript-suggestCodeCandidates",
  config: {
    path: displayPath(repositoryRoot, configPath),
    sha256: sha256Text(configText),
  },
  coverage: {
    configured: pairs.length,
    present: 0,
    skipped: 0,
    passages: 0,
    recall1: 0,
    recall3: 0,
    regressions: 0,
  },
  nativeComparison: {
    status: native ? "pending" : "disabled",
    command: native
      ? "cargo run --quiet --offline -p heron-app --example alignment_bench -- --config <config>"
      : null,
    comparedPassages: 0,
    matchingPassages: 0,
    mismatches: [],
  },
  limitations: [
    "Only fixture pairs whose project directory exists are measured; skipped pairs are not passes.",
    "Metrics cover local lexical candidate ranking only; they do not establish model ranking, AI alignment quality or GPUI visible parity.",
    "A present fixture can pass while other configured fixtures remain absent or unmeasured.",
  ],
  pairs: [],
};

for (const pair of pairs) {
  const project = resolve(repositoryRoot, pair.project);
  if (!existsSync(project)) {
    report.coverage.skipped += 1;
    report.pairs.push({
      name: pair.name,
      project: pair.project,
      status: "skipped",
      reason: `missing project directory: ${pair.project}`,
      baseline: pair.baseline,
      measured: null,
      regression: false,
      files: [],
      annotations: [],
    });
    console.log(`${pair.name}: skipped (missing ${pair.project})`);
    continue;
  }

  const sourceFiles = pair.files.map((relativePath) => {
    const absolutePath = join(project, relativePath);
    const source = readFileSync(absolutePath, "utf8");
    return {
      path: relativePath,
      sha256: sha256Text(source),
      module: parsePythonModule(source),
    };
  });

  const annotationRows = [];
  let recall1 = 0;
  let recall3 = 0;
  for (const [quote, expected] of pair.annotations) {
    const candidates = suggestCodeCandidates(quote, sourceFiles, 3).map(
      (candidate) => ({
        symbol: candidate.symbol,
        path: candidate.path,
        start: candidate.start,
        end: candidate.end,
        score: candidate.score,
        reason: candidate.reason,
      }),
    );
    const expectedHeads = new Set(expected.map(head));
    const hitAt1 = expectedHeads.has(head(candidates[0]?.symbol));
    const hitAt3 = candidates.some((candidate) =>
      expectedHeads.has(head(candidate.symbol)),
    );
    if (hitAt1) recall1 += 1;
    if (hitAt3) recall3 += 1;
    const flag = hitAt3 ? (hitAt1 ? "T1" : "T3") : "--";
    console.log(
      `  ${flag}  ${quote.slice(0, 52).padEnd(54)} -> ${candidates.map((candidate) => candidate.symbol).join(", ") || "(none)"}`,
    );
    annotationRows.push({
      quote,
      expected,
      candidates,
      hitAt1,
      hitAt3,
    });
  }

  const { recall1: expected1, recall3: expected3, total } = pair.baseline;
  const regression = recall1 < expected1 || recall3 < expected3;
  report.coverage.present += 1;
  report.coverage.passages += annotationRows.length;
  report.coverage.recall1 += recall1;
  report.coverage.recall3 += recall3;
  if (regression) report.coverage.regressions += 1;
  report.pairs.push({
    name: pair.name,
    project: pair.project,
    status: "measured",
    baseline: pair.baseline,
    measured: { recall1, recall3, total: annotationRows.length },
    regression,
    files: sourceFiles.map(({ path, sha256 }) => ({ path, sha256 })),
    annotations: annotationRows,
  });
  console.log(
    `${pair.name}: recall@1 ${recall1}/${total}, recall@3 ${recall3}/${total}` +
      (regression
        ? `  REGRESSION (baseline ${expected1}/${expected3})`
        : ""),
  );
}

function sameCandidates(left, right) {
  if (left.length !== right.length) return false;
  return left.every((candidate, index) => {
    const other = right[index];
    return (
      other &&
      candidate.symbol === other.symbol &&
      candidate.path === other.path &&
      candidate.start === other.start &&
      candidate.end === other.end &&
      candidate.score === other.score &&
      candidate.reason === other.reason
    );
  });
}

if (native) {
  const cargo = process.env.CARGO || "cargo";
  const run = spawnSync(
    cargo,
    [
      "run",
      "--quiet",
      "--offline",
      "-p",
      "heron-app",
      "--example",
      "alignment_bench",
      "--",
      "--config",
      configPath,
    ],
    {
      cwd: repositoryRoot,
      encoding: "utf8",
      maxBuffer: 16 * 1024 * 1024,
      windowsHide: true,
    },
  );
  if (run.status !== 0) {
    const detail = (run.error?.message || run.stderr || run.stdout || "")
      .trim()
      .slice(-1200);
    report.nativeComparison = {
      status: "unavailable",
      reason: `native alignment runner failed${detail ? `: ${detail}` : ""}`,
      comparedPassages: 0,
      matchingPassages: 0,
      mismatches: [],
    };
    console.error(`native alignment comparison unavailable${detail ? `: ${detail}` : ""}`);
  } else {
    let nativeReport;
    try {
      nativeReport = JSON.parse(run.stdout);
    } catch (error) {
      report.nativeComparison = {
        status: "unavailable",
        reason: `native alignment runner returned invalid JSON: ${error.message}`,
        comparedPassages: 0,
        matchingPassages: 0,
        mismatches: [],
      };
    }
    if (nativeReport) {
      if (
        nativeReport.format !== "heron-alignment-native-v1" ||
        !Array.isArray(nativeReport.pairs)
      ) {
        report.nativeComparison = {
          status: "unavailable",
          reason: "native alignment runner returned an unexpected report shape",
          comparedPassages: 0,
          matchingPassages: 0,
          mismatches: [],
        };
      } else {
        const byName = new Map(
          nativeReport.pairs.map((pair) => [pair.name, pair]),
        );
        for (const pair of report.pairs) {
          if (pair.status !== "measured") continue;
          const nativePair = byName.get(pair.name);
          const mismatches = [];
          if (!nativePair || nativePair.status !== "measured") {
            mismatches.push("native pair missing or not measured");
          } else {
            if (
              nativePair.measured?.recall1 !== pair.measured.recall1 ||
              nativePair.measured?.recall3 !== pair.measured.recall3 ||
              nativePair.measured?.total !== pair.measured.total
            ) {
              mismatches.push("recall totals differ");
            }
            if (nativePair.annotations.length !== pair.annotations.length) {
              mismatches.push("annotation count differs");
            } else {
              for (let index = 0; index < pair.annotations.length; index += 1) {
                const legacyRow = pair.annotations[index];
                const nativeRow = nativePair.annotations[index];
                report.nativeComparison.comparedPassages += 1;
                if (
                  nativeRow.hitAt1 === legacyRow.hitAt1 &&
                  nativeRow.hitAt3 === legacyRow.hitAt3 &&
                  sameCandidates(legacyRow.candidates, nativeRow.candidates)
                ) {
                  report.nativeComparison.matchingPassages += 1;
                } else {
                  mismatches.push(`passage ${index + 1} candidates differ`);
                }
              }
            }
          }
          pair.native = nativePair
            ? {
                status: nativePair.status,
                measured: nativePair.measured,
              }
            : { status: "missing", measured: null };
          if (mismatches.length > 0) {
            report.nativeComparison.mismatches.push({
              name: pair.name,
              reasons: mismatches,
            });
          }
        }
        report.nativeComparison.status =
          report.nativeComparison.mismatches.length === 0 ? "matched" : "mismatch";
      }
    }
  }
}

if (reportPath) {
  mkdirSync(dirname(reportPath), { recursive: true });
  writeFileSync(reportPath, `${JSON.stringify(report, null, 2)}\n`);
  console.log(`report: ${displayPath(repositoryRoot, reportPath)}`);
}

const nativeFailed =
  native &&
  (report.nativeComparison.status === "unavailable" ||
    report.nativeComparison.status === "mismatch");
process.exitCode = report.coverage.regressions > 0 || nativeFailed ? 1 : 0;
