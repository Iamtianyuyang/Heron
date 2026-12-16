import { createHash } from "node:crypto";
import { appendFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..", "..");
const base = path.join(root, "tmp", "dev");
mkdirSync(base, { recursive: true });
const run = mkdtempSync(path.join(base, "e2e-"));
const project = path.join(run, "project");
const data = path.join(run, "data");
const scenario = process.env.HERON_SEED_SCENARIO ?? "";

function seedReadingLayout() {
  const file = path.join(project, "code", "ddpm.py");
  writeFileSync(file, "# " + "long line ".repeat(32) + "\n" + readFileSync(file, "utf8"));
  const passages = [
    "DDPM learns to reverse a gradual noising process.", "The model is trained",
    "The implementation here", "Given a data point", "A single sample is obtained as",
    "The simplified objective is", "Generation starts with", "The demo uses the cosine schedule",
    "The demo is intentionally small.", "Tests check schedule monotonicity",
  ];
  const regions = passages.map((text, index) => {
    const quote = { text, prefix: "", suffix: "", ordinal: 1,
      hash: "sha256:" + createHash("sha256").update(text).digest("hex") };
    const validation = index === passages.length - 1;
    return {
      id: validation ? "reg_check_schedule" : "reg_read_" + index,
      label: validation ? "check schedule monotonic" : index ? text : text.repeat(4),
      theory: { path: "theory/ddpm.md", heading: [], start: quote, end: quote },
      kind: "other", summary: "", source: "user", review: "confirmed", muted: false,
    };
  });
  writeFileSync(path.join(project, "theory", "links.yaml"),
    JSON.stringify({ schema: 3, regions, links: [], evidence: [] }), { flag: "wx" });
}

// The bundled example is unannotated. Keep these explicit test anchors
// isolated from the user's project and the example shipped with the app.
function seedConnectors() {
  const lines = readFileSync(path.join(project,"code","ddpm.py"),"utf8").split(/\r?\n/);
  const paper = "theory/ddpm.md";
  const finger = text => "sha256:" + createHash("sha256").update(text).digest("hex");
  const regions=[], links=[];
  for (const [symbol,text] of [
    ["eight_gaussians","The implementation here"],
    ["cosine_schedule","Given a data point"],
    ["time_features","A single sample is obtained as"],
  ]) {
    const quote={text,ordinal:1,prefix:"",suffix:"",hash:finger(text)};
    const start=lines.findIndex(line=>line.startsWith("def "+symbol+"("))+1;
    if(!start) throw new Error("Missing fixture "+symbol);
    const snippet=lines.slice(start-1,start+2).join("\n");
    const id="reg_"+symbol;
    regions.push({id,label:text,theory:{path:paper,heading:[],start:quote,end:quote},
      kind:"other",summary:"",source:"user",review:"confirmed",muted:false});
    links.push({id:"lnk_"+symbol,region_id:id,role:"implements",theory:{path:paper,quote},
      code:{path:"code/ddpm.py",symbol,start,end:start+2,snippet,hash:finger(snippet)},source:"user",review:"confirmed"});
  }
  writeFileSync(path.join(project,"theory","links.yaml"),
    JSON.stringify({schema:3,regions,links,evidence:[]}),{flag:"wx"});
}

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

function seedSourceTreeScale() {
  const source = process.env.HERON_E2E_LARGE_REPO;
  if (!source || !existsSync(source)) {
    throw new Error("source-tree-scale needs HERON_E2E_LARGE_REPO pointing at a real repository checkout");
  }
  mkdirSync(project, { recursive: true });
  writeFileSync(
    path.join(project, "project.yaml"),
    'schema_version: "0.1"\nname: vLLM repository scale (E2E)\ndescription: Disposable copy of a pinned large open-source repository for source navigation checks.\n',
  );
  // A junction would leave the canonical project root during file reads, so
  // the isolated fixture contains a real copy. Git's ignored object database
  // is not part of what the explorer reads.
  cpSync(source, path.join(project, "code"), {
    recursive: true,
    filter: (entry) => path.basename(entry) !== ".git",
  });
}

function seedCodeMemory() {
  const source = process.env.HERON_E2E_CBM_PROJECT;
  if (source) {
    if (!existsSync(source)) {
      throw new Error("code-memory needs HERON_E2E_CBM_PROJECT pointing at a real project folder");
    }
    cpSync(source, project, {
      recursive: true,
      filter: (entry) =>
        ![".git", ".heron", ".heron.lock", "__pycache__", "data"].includes(path.basename(entry)),
    });
  } else {
    mkdirSync(path.join(project, "code", "csrc"), { recursive: true });
    mkdirSync(path.join(project, "theory"), { recursive: true });
    mkdirSync(path.join(project, "papers"), { recursive: true });
    writeFileSync(
      path.join(project, "project.yaml"),
      'schema_version: "0.1"\nname: Code memory (E2E)\ndescription: Disposable project for codebase-memory-mcp structure and location checks.\n',
    );
    writeFileSync(
      path.join(project, "code", "demo.py"),
      [
        '"""Small attention fixture for codebase-memory-mcp checks."""',
        "",
        "class FlashSelfAttention:",
        "    def __init__(self):",
        "        self.scale = 1.0",
        "",
        "    def forward(self, query, key, value):",
        "        return scaled_dot_product_attention(query, key, value, self.scale)",
        "",
        "",
        "def scaled_dot_product_attention(query, key, value, scale):",
        "    return query, key, value, scale",
        "",
      ].join("\n"),
    );
    writeFileSync(
      path.join(project, "code", "csrc", "kernel.cu"),
      [
        "struct BlockInfo {",
        "  int d;",
        "  int seqlen;",
        "};",
        "",
        "__device__ void compute_attn_1rowblock(BlockInfo info) {",
        "  int x = info.d;",
        "}",
        "",
      ].join("\n"),
    );
  }
  const quote = "FlashSelfAttention computes scaled dot product attention with softmax.";
  const hash = createHash("sha256").update(quote).digest("hex");
  writeFileSync(
    path.join(project, "theory", "attention.md"),
    [
      "# Scaled Dot-Product Attention",
      "",
      quote,
      "",
      "The forward pass projects queries, keys and values before applying the mask.",
      "",
    ].join("\n"),
  );
  const links = path.join(project, "theory", "links.yaml");
  if (!existsSync(links)) {
    const anchor = { text: quote, prefix: "", suffix: "", ordinal: 1, hash: "sha256:" + hash };
    writeFileSync(
      links,
      JSON.stringify({
        schema: 3,
        regions: [
          {
            id: "reg_flash_self_attention",
            label: "FlashSelfAttention 原理",
            theory: { path: "theory/attention.md", heading: [], start: anchor, end: anchor },
            kind: "other",
            summary: "",
            source: "user",
            review: "confirmed",
            muted: false,
          },
        ],
        links: [],
        evidence: [],
      }),
    );
  }
}

function seedEditorFiles() {
  mkdirSync(path.join(project, "code"), { recursive: true });
  mkdirSync(path.join(project, "data"), { recursive: true });
  mkdirSync(path.join(project, ".github", "workflows"), { recursive: true });
  mkdirSync(path.join(project, "theory"), { recursive: true });
  mkdirSync(path.join(project, "papers"), { recursive: true });
  writeFileSync(
    path.join(project, "project.yaml"),
    'schema_version: "0.1"\nname: Editor files (E2E)\ndescription: Disposable project for arbitrary text, hidden and encoded file checks.\n',
  );
  writeFileSync(path.join(project, "code", "Dockerfile"), "FROM scratch\n# docker needle\n");
  writeFileSync(path.join(project, "code", "Makefile"), "all:\n\techo make needle\n");
  writeFileSync(path.join(project, "code", "legacy.in"), "%token ATTENTION\n# unknown ext needle\n");
  writeFileSync(
    path.join(project, "code", "Legacy.java"),
    "class Legacy {\n  int solve() { return 42; }\n}\n",
  );
  writeFileSync(path.join(project, "code", "config.json"), '{\n  "name": "e2e",\n  "debug": true\n}\n');
  writeFileSync(path.join(project, ".gitignore"), "*.pyc\n# ignore needle\n");
  writeFileSync(path.join(project, ".github", "workflows", "ci.yml"), "name: ci\n# hidden needle\n");
  writeFileSync(
    path.join(project, "code", "legacy_gbk.py"),
    Buffer.concat([
      Buffer.from("def legacy():\n    # "),
      Buffer.from([0xd6, 0xd0, 0xce, 0xc4, 0xd7, 0xa2, 0xca, 0xcd]),
      Buffer.from("\n    return 1\n"),
    ]),
  );
  writeFileSync(
    path.join(project, "code", "legacy_utf16.c"),
    Buffer.concat([
      Buffer.from([0xff, 0xfe]),
      Buffer.from("// 中文注释\nint legacy = 1;\n", "utf16le"),
    ]),
  );
  writeFileSync(
    path.join(project, "data", "big.txt"),
    "# big text file\n" + "x = 1\n".repeat(400_000),
  );
  writeFileSync(
    path.join(project, "code", "image.png"),
    Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
      "base64",
    ),
  );
  writeFileSync(
    path.join(project, "code", "binary.dat"),
    Buffer.from([0x00, 0x01, 0x02, 0x03, 0x00, 0x04, 0x05, 0x06]),
  );
}

function seedSidebarLayout() {
  const codeDir = path.join(project, "code");
  mkdirSync(path.join(codeDir, "sub"), { recursive: true });
  writeFileSync(
    path.join(codeDir, "sub", "attention.py"),
    "def scaled_dot_product(q, k, v):\n    scores = q @ k.T\n    return scores @ v\n",
  );
  writeFileSync(
    path.join(project, "theory", "extra.md"),
    "# Sidebar layout notes\n\nSecond theory document for the sidebar region checks.\n",
  );
  const ddpm = readFileSync(path.join(codeDir, "ddpm.py"), "utf8");
  const lines = ddpm.split(/\r?\n/);
  const paper = "theory/ddpm.md";
  const finger = (text) => "sha256:" + createHash("sha256").update(text).digest("hex");
  const regions = [];
  const links = [];
  for (const [symbol, text] of [
    ["eight_gaussians", "The implementation here"],
    ["cosine_schedule", "Given a data point"],
    ["time_features", "A single sample is obtained as"],
    ["train_ddpm", "The simplified objective is"],
    ["sample_ddpm", "Generation starts with"],
  ]) {
    const quote = { text, ordinal: 1, prefix: "", suffix: "", hash: finger(text) };
    const start = lines.findIndex((line) => line.startsWith("def " + symbol + "(")) + 1;
    if (!start) throw new Error("Missing sidebar fixture " + symbol);
    const snippet = lines.slice(start - 1, start + 2).join("\n");
    const id = "reg_" + symbol;
    regions.push({
      id,
      label: text,
      theory: { path: paper, heading: [], start: quote, end: quote },
      kind: "other",
      summary: "",
      source: "user",
      review: "confirmed",
      muted: false,
    });
    links.push({
      id: "lnk_" + symbol,
      region_id: id,
      role: "implements",
      theory: { path: paper, quote },
      code: { path: "code/ddpm.py", symbol, start, end: start + 2, snippet, hash: finger(snippet) },
      source: "user",
      review: "confirmed",
    });
  }
  writeFileSync(
    path.join(project, "theory", "links.yaml"),
    JSON.stringify({ schema: 3, regions, links, evidence: [] }, null, 2),
    { flag: "wx" },
  );
}

if (scenario === "close-active-run") {
  seedCloseActiveRun();
} else if (scenario === "issue14") {
  seedIssue14();
} else if (scenario === "reference-contract") {
  seedReferenceContract();
} else if (scenario === "source-tree-scale") {
  seedSourceTreeScale();
} else if (scenario === "code-memory") {
  seedCodeMemory();
} else if (scenario === "editor-files") {
  seedEditorFiles();
} else if (scenario === "sidebar-layout") {
  cpSync(path.join(root, "examples", "ddpm-2d"), project, {
    recursive: true,
    filter: (source) =>
      ![".heron", ".heron.lock", "__pycache__", ".git", "data"].includes(path.basename(source)),
  });
  seedSidebarLayout();
} else if (scenario === "flash-attention") {
  cpSync(path.join(root, "examples", "flash-attention"), project, {
    recursive: true,
    filter: (source) => {
      const base = path.basename(source);
      if ([".heron", ".heron.lock", "__pycache__", ".git"].includes(base)) return false;
      if (process.env.HERON_FLASH_NO_LINKS === "1" &&
          source.replaceAll("\\", "/").endsWith("/theory/links.yaml")) return false;
      return true;
    },
  });
} else {
  cpSync(path.join(root, "examples", "ddpm-2d"), project, {
    recursive: true,
    // A developer may have opened the example directly in Heron; its runtime
    // state (locks, Agent sessions) must not leak into the seeded project.
    filter: (source) =>
      ![".heron", ".heron.lock", "__pycache__", ".git", "data"].includes(path.basename(source)),
  });
  const theory = path.join(project, "theory", "ddpm.md");
  if (scenario === "reading-layout") seedReadingLayout();
  if (scenario === "desk-connectors") seedConnectors();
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
      "source-tree-scale": "vLLM repository scale (E2E)",
      "code-memory": "Code memory (E2E)",
      "editor-files": "Editor files (E2E)",
      "sidebar-layout": "DDPM 2D (E2E)",
      "flash-attention": "FlashAttention 论文与官方实现",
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
