import { createHash } from "node:crypto";
import { appendFileSync, cpSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..", "..");
const base = path.join(root, "tmp", "dev");
mkdirSync(base, { recursive: true });
const run = mkdtempSync(path.join(base, "e2e-"));
const project = path.join(run, "project");
const data = path.join(run, "data");
const scenario = process.env.HERON_SEED_SCENARIO ?? "";

function seedCloseActiveRun() {
  mkdirSync(path.join(project, "experiments"), { recursive: true });
  mkdirSync(path.join(project, "code"), { recursive: true });
  mkdirSync(path.join(project, "theory"), { recursive: true });
  writeFileSync(
    path.join(project, "project.yaml"),
    'schema_version: "0.1"\nname: Close active run\ndescription: Disposable project for the window-close scenario.\n',
  );
  writeFileSync(
    path.join(project, "experiments", "experiment.yaml"),
    [
      'schema_version: "0.1"',
      "id: close-active-run",
      "name: Close active run",
      'version: "0.1.0"',
      "runner:",
      "  kind: python",
      "  entry: experiments/runner.py",
      "  timeout_seconds: 120",
      "  dependencies: []",
      "parameters: {}",
      "outputs: []",
      "validation:",
      "  checks: []",
      "",
    ].join("\n"),
  );
  writeFileSync(
    path.join(project, "experiments", "runner.py"),
    [
      '"""Long-running runner used to verify the window-close cancellation path."""',
      "",
      "import json",
      "import sys",
      "import time",
      "from pathlib import Path",
      "",
      'args = sys.argv[1:]',
      'output = Path(args[args.index("--output") + 1]) if "--output" in args else None',
      "if output is not None:",
      '    output.mkdir(parents=True, exist_ok=True)',
      '    with (output / "events.jsonl").open("a", encoding="utf-8") as handle:',
      "        handle.write(",
      "            json.dumps(",
      "                {",
      '                    "seq": 0,',
      '                    "ts": time.time(),',
      '                    "type": "progress",',
      '                    "progress": 1,',
      '                    "message": "close-active-run started",',
      "                }",
      "            )",
      '            + "\\n"',
      "        )",
      "        handle.flush()",
      'print("close-active-run started", flush=True)',
      "time.sleep(120)",
      "",
    ].join("\n"),
  );
  writeFileSync(path.join(project, "code", "main.py"), "VALUE = 1\n");
  writeFileSync(
    path.join(project, "theory", "notes.md"),
    "# Close check\n\nDisposable theory note for the window-close scenario.\n",
  );
}

function seedIssue14() {
  const theory = path.join(project, "theory");
  const code = path.join(project, "code");
  mkdirSync(theory, { recursive: true });
  mkdirSync(code, { recursive: true });
  writeFileSync(path.join(project, "project.yaml"), 'schema_version: "0.1"\nname: Shared formula (E2E)\n');
  const before = Array.from({ length: 7 }, (_, i) => `Background paragraph ${i + 1}.`);
  const after = Array.from({ length: 20 }, (_, i) => `Discussion paragraph ${i + 1}.`);
  writeFileSync(path.join(theory, "ddpm.md"), ["# Shared formula", ...before, "$$\nx = 1\n$$", ...after, ""].join("\n\n"));
  writeFileSync(path.join(theory, "other.md"), "# Another document\n\nThis document has no regions.\n");
  writeFileSync(path.join(code, "model.py"), "# Linked values\nalpha = 1\nbeta = 1\n");
  writeFileSync(path.join(code, "notes.py"), "# Unlinked notes\nnote = 0\n");

  const hash = (text) => `sha256:${createHash("sha256").update(text).digest("hex")}`;
  const quote = { text: "x=1", hash: hash("x=1") };
  const theoryPath = "theory/ddpm.md";
  const regions = [
    { id: "reg_62d0cb1eeca7487c805f6955bc211543", label: "QA 公式乙", color: 7 },
    { id: "reg_8201143191ff492994d133ffd4be88c5", label: "QA 公式甲", color: 2 },
  ].map((region) => ({
    ...region,
    theory: { path: theoryPath, start: quote, end: quote },
    kind: "definition",
    summary: "",
    source: "user",
    review: "confirmed",
  }));
  const links = regions.map((region, i) => {
    const name = ["alpha", "beta"][i];
    const snippet = `${name} = 1`;
    return {
      id: `lnk_${name}`,
      region_id: region.id,
      theory: { path: theoryPath, quote },
      code: { path: "code/model.py", start: i + 2, end: i + 2, snippet, hash: hash(snippet) },
    };
  });
  const registry = `${JSON.stringify({ schema: 3, regions, links }, null, 2)}\n`;
  writeFileSync(path.join(theory, "links.yaml"), registry);
  writeFileSync(path.join(run, "links-base.yaml"), registry);
}

function seedReferenceContract() {
  mkdirSync(path.join(project, "code", "tests"), { recursive: true });
  mkdirSync(path.join(project, "theory"), { recursive: true });
  mkdirSync(path.join(project, "papers"), { recursive: true });
  writeFileSync(
    path.join(project, "project.yaml"),
    'schema_version: "0.1"\nname: Reference contract (E2E)\ndescription: Disposable project for the docstring reference and slug contract.\n',
  );
  writeFileSync(
    path.join(project, "code", "model.py"),
    [
      '"""Reference contract fixture."""',
      "",
      "def solve():",
      '    """Solve.',
      "",
      "    Theory: papers/paper.pdf",
      "    Theory: theory/notes.md#notes-1",
      "    Theory: theory/notes.md#_private",
      "    Theory: theory/notes.md#linked-notes",
      "    Theory: theory\\notes.md",
      "    Validation: code/tests/test_model.py::test_present",
      "    Validation: code/tests/test_model.py::test_alias",
      '    """',
      "    return 1",
      "",
    ].join("\n"),
  );
  writeFileSync(
    path.join(project, "code", "tests", "test_model.py"),
    "def test_present():\n    pass\n\n\ntest_alias = test_present\n",
  );
  writeFileSync(
    path.join(project, "theory", "notes.md"),
    "# Notes title\n\n##\n\n## _private\n\n## [Linked Notes](https://example.com)\n\n## Notes\n\n## Notes ##\n\nTime Stepping\n-------------\n",
  );
  // The algorithm view only checks that this file exists; it must never be
  // read as text.
  writeFileSync(
    path.join(project, "papers", "paper.pdf"),
    "%PDF-1.4\n% E2E fixture, not a real PDF\n",
  );
}

if (scenario === "close-active-run") {
  seedCloseActiveRun();
} else if (scenario === "issue14") {
  seedIssue14();
} else if (scenario === "reference-contract") {
  seedReferenceContract();
} else {
  cpSync(path.join(root, "examples", "ddpm-2d"), project, {
    recursive: true,
    // A developer may have opened the example directly in Heron; its runtime
    // state (locks, Agent sessions) must not leak into the seeded project.
    filter: (source) =>
      ![".heron", ".heron.lock", "__pycache__", ".git", "data"].includes(path.basename(source)),
  });
  const theory = path.join(project, "theory", "ddpm.md");
  if (process.env.HERON_SEED_EXTERNAL_LINK === "1") {
    appendFileSync(theory, "\n\n[external-audit](http://127.0.0.1:8765/clicked)\n");
  }
}
const recents = [
  {
    root: project,
    name: {
      "close-active-run": "Close active run (E2E)",
      issue14: "Shared formula (E2E)",
      "reference-contract": "Reference contract (E2E)",
    }[scenario] ?? "DDPM 2D (E2E)",
  },
];
if (process.env.HERON_SEED_UI_V2 === "1") {
  // The start screen is judged on a believable recent-project list, so the
  // visual-review scenario gets three extra real project folders.
  for (const [folder, name] of [
    ["flow-matching", "Flow Matching 实验"],
    ["tokenizer-study", "Tokenizer 研究"],
    ["diffusion-notes", "扩散模型论文笔记"],
  ]) {
    const root = path.join(run, "ui-v2-projects", folder);
    mkdirSync(path.join(root, "code"), { recursive: true });
    mkdirSync(path.join(root, "theory"), { recursive: true });
    writeFileSync(path.join(root, "project.yaml"), `schema_version: "0.1"\nname: ${name}\n`);
    writeFileSync(path.join(root, "code", "main.py"), "VALUE = 1\n");
    writeFileSync(path.join(root, "theory", "notes.md"), `# ${name}\n`);
    recents.push({ root, name });
  }
}
writeFileSync(path.join(run, "ui-v2-roots.json"), JSON.stringify(recents));
mkdirSync(data);
const config = { recent_projects: recents };
if (scenario === "close-active-run" && process.env.HERON_PYTHON) {
  config.python = process.env.HERON_PYTHON;
}
writeFileSync(path.join(data, "config.json"), JSON.stringify(config));
console.log(run);
