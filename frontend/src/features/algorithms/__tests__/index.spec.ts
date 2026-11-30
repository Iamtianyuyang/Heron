import { describe, expect, it } from "vitest";
import { buildAlgorithmIndex } from "../index";

function source(paths: string[]) {
  return {
    entries: paths.map((path) => ({ path, kind: "file" as const, size: 10 })),
    readFile: async () => "def solve():\n    return 1\n",
  };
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
});
