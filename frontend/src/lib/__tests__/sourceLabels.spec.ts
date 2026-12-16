import { describe, expect, it } from "vitest";
import { sourceLabels } from "../files";

describe("Names in a paper's implementation list", () => {
  it("distinguishes repositories without printing long paths when a basename is enough", () => {
    const paths = ["code/a/src/ddpm.py", "code/b/src/ddpm.py", "other/ddpm.py", "main.py", "main.py"];
    const names = sourceLabels(paths);
    expect(paths.map(key => names.get(key))).toEqual(["a/src/ddpm.py", "b/src/ddpm.py", "other/ddpm.py", "main.py", "main.py"]);
    expect(sourceLabels([...paths].reverse())).toEqual(names);
  });
  it("retains a file at the root and handles the same folder name at different depths", () => {
    const paths = ["model.py", "src/model.py", "code/src/model.py", "code/src/model.py"];
    expect([...sourceLabels(paths).values()]).toEqual(paths.slice(0,3));
  });
});
