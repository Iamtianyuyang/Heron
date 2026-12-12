import { describe, expect, it } from "vitest";
import type { ProjectEntry } from "../../../lib/types";
import { buildAlgorithmIndex } from "../index";
import {
  FILE_READ_CONCURRENCY,
  MAX_REFERENCES_PER_MODULE,
  MAX_REFERENCES_PER_SYMBOL,
} from "../limits";

function source(paths: string[]) {
  return {
    entries: paths.map((path) => ({ path, kind: "file" as const, size: 10 })),
    readFile: async () => "def solve():\n    return 1\n",
  };
}

const MODULE_PATH = "code/solve.py";

/** A module whose functions each declare `theory` references in the docstring. */
function moduleSource(theoryPerFunction: number[]): string {
  const lines = ['"""Capped module."""'];
  theoryPerFunction.forEach((count, index) => {
    lines.push(
      "",
      `def solve_${index}():`,
      '    """Solve.',
      ...Array.from(
        { length: count },
        (_, reference) => `    Theory: theory/t${index}_${reference}.md`,
      ),
      '    """',
      "    return 1",
    );
  });
  return lines.join("\n");
}

function entriesFor(theoryPerFunction: number[]): ProjectEntry[] {
  const entries: ProjectEntry[] = [
    { path: MODULE_PATH, kind: "file", size: 1024 },
  ];
  theoryPerFunction.forEach((count, index) => {
    for (let reference = 0; reference < count; reference += 1) {
      entries.push({
        path: `theory/t${index}_${reference}.md`,
        kind: "file",
        size: 10,
      });
    }
  });
  return entries;
}

describe("algorithm index code roots", () => {
  it("indexes only files under the configured roots", async () => {
    const index = await buildAlgorithmIndex(
      source(["src/model.py", "docs/guide.py", "code/legacy.py"]),
      { codeRoots: ["src"] },
    );
    expect(index.modules.map((module) => module.path)).toEqual(["src/model.py"]);
  });

  it("keeps the code/ default", async () => {
    const index = await buildAlgorithmIndex(
      source(["src/model.py", "code/legacy.py"]),
    );
    expect(index.modules.map((module) => module.path)).toEqual([
      "code/legacy.py",
    ]);
  });

  it("reports no notice when references fit the caps", async () => {
    const index = await buildAlgorithmIndex(source(["code/legacy.py"]));
    expect(index.notices).toEqual([]);
  });
});

describe("algorithm index reference contract", () => {
  it("resolves a PDF theory reference without reading it", async () => {
    const module = [
      '"""Module."""',
      "def solve():",
      '    """Solve.',
      "    Theory: papers/paper.pdf",
      '    """',
      "    return 1",
    ].join("\n");
    const reads: string[] = [];
    const index = await buildAlgorithmIndex({
      entries: [
        { path: MODULE_PATH, kind: "file", size: 10 },
        { path: "papers/paper.pdf", kind: "file", size: 10 },
      ],
      readFile: async (path) => {
        reads.push(path);
        if (path === MODULE_PATH) {
          return module;
        }
        throw new Error(`unexpected read: ${path}`);
      },
    });

    expect(index.modules[0].theory[0].state).toBe("resolved");
    expect(reads).toEqual([MODULE_PATH]);
  });

  it("rejects a backslash theory reference without reading it", async () => {
    const module = [
      '"""Module."""',
      "def solve():",
      '    """Solve.',
      "    Theory: theory\\notes.md",
      '    """',
      "    return 1",
    ].join("\n");
    const reads: string[] = [];
    const index = await buildAlgorithmIndex({
      entries: [
        { path: MODULE_PATH, kind: "file", size: 10 },
        { path: "theory/notes.md", kind: "file", size: 10 },
      ],
      readFile: async (path) => {
        reads.push(path);
        if (path === MODULE_PATH) {
          return module;
        }
        throw new Error(`unexpected read: ${path}`);
      },
    });

    expect(index.modules[0].theory[0].state).toBe("unsafe");
    expect(reads).toEqual([MODULE_PATH]);
  });
});

describe("algorithm index reference caps", () => {
  it("caps one symbol's references and reports the surplus once", async () => {
    const total = 10_000;
    const theories = [total];
    const module = moduleSource(theories);
    const reads: string[] = [];
    const index = await buildAlgorithmIndex({
      entries: entriesFor(theories),
      readFile: async (path) => {
        reads.push(path);
        return path === MODULE_PATH ? module : "# Heading\n";
      },
    });

    expect(index.modules).toHaveLength(1);
    expect(index.modules[0].theory).toHaveLength(MAX_REFERENCES_PER_SYMBOL);
    expect(reads.filter((path) => path.startsWith("theory/"))).toHaveLength(
      MAX_REFERENCES_PER_SYMBOL,
    );
    expect(index.notices).toHaveLength(1);
    expect(index.notices[0]).toContain(
      String(total - MAX_REFERENCES_PER_SYMBOL),
    );
  });

  it("caps references per module even when each symbol is under the symbol cap", async () => {
    const theories = Array.from({ length: 100 }, () => 2);
    const module = moduleSource(theories);
    const reads: string[] = [];
    const index = await buildAlgorithmIndex({
      entries: entriesFor(theories),
      readFile: async (path) => {
        reads.push(path);
        return path === MODULE_PATH ? module : "# Heading\n";
      },
    });

    const total = theories.reduce((sum, count) => sum + count, 0);
    expect(index.modules[0].theory).toHaveLength(MAX_REFERENCES_PER_MODULE);
    expect(reads.filter((path) => path.startsWith("theory/"))).toHaveLength(
      MAX_REFERENCES_PER_MODULE,
    );
    expect(index.notices).toHaveLength(1);
    expect(index.notices[0]).toContain(
      String(total - MAX_REFERENCES_PER_MODULE),
    );
  });
});

describe("algorithm index file reads", () => {
  it("never has more than FILE_READ_CONCURRENCY reads in flight", async () => {
    const theories = Array.from({ length: 20 }, () => 2);
    const module = moduleSource(theories);
    let active = 0;
    let maxActive = 0;
    const waiting: Array<() => void> = [];
    const build = buildAlgorithmIndex({
      entries: entriesFor(theories),
      readFile: (path) => {
        active += 1;
        maxActive = Math.max(maxActive, active);
        return new Promise<string>((resolve) => {
          waiting.push(() => {
            active -= 1;
            resolve(path === MODULE_PATH ? module : "# Heading\n");
          });
        });
      },
    });

    let done = false;
    void build.then(
      () => {
        done = true;
      },
      () => {
        done = true;
      },
    );
    for (let guard = 0; !done && guard < 10_000; guard += 1) {
      waiting.splice(0).forEach((release) => release());
      await Promise.resolve();
    }
    expect(done).toBe(true);
    const index = await build;

    expect(maxActive).toBe(FILE_READ_CONCURRENCY);
    expect(maxActive).toBeLessThanOrEqual(FILE_READ_CONCURRENCY);
    expect(index.modules).toHaveLength(1);
  });

  it("reads only references that exist in the project tree", async () => {
    const module = [
      '"""Module."""',
      "def solve():",
      '    """Solve.',
      "    Theory: theory/present.md",
      "    Theory: theory/absent.md",
      "    Validation: code/tests/test_ok.py::test_ok",
      '    """',
      "    return 1",
    ].join("\n");
    const files = new Map([
      [MODULE_PATH, module],
      ["theory/present.md", "# Present\n"],
      ["code/tests/test_ok.py", "def test_ok():\n    pass\n"],
    ]);
    const reads: string[] = [];
    const index = await buildAlgorithmIndex({
      entries: [...files.keys()].map((path) => ({
        path,
        kind: "file" as const,
        size: 10,
      })),
      readFile: async (path) => {
        reads.push(path);
        const content = files.get(path);
        if (content === undefined) {
          throw new Error(`unexpected read: ${path}`);
        }
        return content;
      },
    });

    expect(reads.sort()).toEqual([
      "code/solve.py",
      "code/tests/test_ok.py",
      "theory/present.md",
    ]);
    const theory = index.modules[0].theory;
    expect(
      theory.find((item) => item.reference.includes("absent"))?.state,
    ).toBe("missing-file");
    expect(
      theory.find((item) => item.reference.includes("present"))?.state,
    ).toBe("resolved");
    expect(index.modules[0].validation[0].state).toBe("resolved");
  });
});
