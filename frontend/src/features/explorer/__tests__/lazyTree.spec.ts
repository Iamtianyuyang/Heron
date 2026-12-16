import { describe, expect, it } from "vitest";
import { isTextPath } from "../../../lib/files";
import {
  chainTerminals,
  lazyNode,
  lazyRows,
  scopeCrumbs,
  type LazyDirectories,
} from "../lazyTree";

function bucket(paths: string[], kind: "dir" | "file" = "dir", hasMore = false) {
  return {
    entries: paths.map((path) =>
      lazyNode(
        {
          path,
          kind,
          size: kind === "file" ? 20 : null,
        },
        isTextPath,
      ),
    ),
    offset: 0,
    total: paths.length + (hasMore ? 100 : 0),
    hasMore,
    truncated: false,
  };
}

describe("lazy directory tree", () => {
  it("collapses only single-directory chains and keeps every real path", () => {
    const directories: LazyDirectories = {
      "": bucket(["src"]),
      src: bucket(["src/models"]),
      "src/models": bucket(["src/models/diffusion"]),
      "src/models/diffusion": bucket(["src/models/diffusion/modules", "src/models/diffusion/schedulers"]),
      "src/models/diffusion/modules": bucket(["src/models/diffusion/modules/attention"]),
      "src/models/diffusion/modules/attention": bucket(["src/models/diffusion/modules/attention/paged.py"], "file"),
    };
    const rows = lazyRows(directories, "", new Set());
    expect(rows).toHaveLength(1);
    expect(rows[0].chain.map((part) => part.name)).toEqual([
      "src", "models", "diffusion",
    ]);
    expect(rows[0].path).toBe("src/models/diffusion");
    expect(rows[0].expanded).toBe(false);
  });

  it("reveals branching children one indentation level beneath the compact row", () => {
    const directories: LazyDirectories = {
      "": bucket(["src"]),
      src: bucket(["src/models"]),
      "src/models": bucket(["src/models/attention.py"], "file"),
    };
    const rows = lazyRows(directories, "", new Set(["src/models"]));
    expect(rows[0].chain.map((part) => part.path)).toEqual(["src", "src/models"]);
    expect(rows[0].expanded).toBe(true);
    expect(rows[1]).toMatchObject({
      path: "src/models/attention.py",
      kind: "file",
      depth: 1,
      category: "text",
    });
  });

  it("does not compact a directory whose next page has not arrived", () => {
    const directories: LazyDirectories = {
      "": bucket(["tests"], "dir", true),
    };
    const rows = lazyRows(directories, "", new Set(["tests"]));
    expect(rows.map((row) => row.kind)).toEqual(["dir", "more"]);
    expect(rows[1].name).toContain("继续加载");
  });

  it("discovers only missing chain terminals and supports scoped breadcrumbs", () => {
    const first = bucket(["src"]);
    const directories: Record<string, typeof first> = { "": first };
    expect(chainTerminals(first, directories)).toEqual(["src"]);
    directories.src = bucket(["src/models"]);
    directories["src/models"] = bucket(["src/models/attention.py"], "file");
    expect(chainTerminals(first, directories)).toEqual([]);
    expect(scopeCrumbs("src/models/attention")).toEqual([
      { name: "项目根目录", path: "" },
      { name: "src", path: "src" },
      { name: "models", path: "src/models" },
      { name: "attention", path: "src/models/attention" },
    ]);
  });
});
