import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { useWorkspace } from "../useWorkspace";
import { writeEditorTabs } from "../../lib/editorSession";
import { rememberTheoryPath } from "../../lib/theorySession";
import type { Bridge, ProjectInfo, ProjectTree } from "../../lib/types";

const ROOT = "/work/demo";

function project(root = ROOT): ProjectInfo {
  return {
    name: "Demo",
    description: null,
    root,
    branch: null,
    revision: null,
    dirty: false,
    missingDirs: [],
    codeRoots: ["code"],
  };
}

function bridge(tree: ProjectTree): Bridge {
  return {
    mode: "unavailable",
    getOpenProject: async () => project(),
    getProjectTree: async () => tree,
    readProjectFile: async (path: string) => ({ path, content: path }),
    listRecentProjects: async () => [],
  } as unknown as Bridge;
}

const tree: ProjectTree = {
  truncated: false,
  entries: [
    { path: "code/ddpm.py", kind: "file", size: 1 },
    { path: "code/aaa.py", kind: "file", size: 1 },
    { path: "theory/ddpm.md", kind: "file", size: 1 },
    { path: "theory/aaa.md", kind: "file", size: 1 },
    { path: "experiments/README.md", kind: "file", size: 1 },
    { path: "experiments/aaa.txt", kind: "file", size: 1 },
  ],
};

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  window.localStorage.clear();
});

describe("project entry defaults", () => {
  it("opens the first files instead of preferring research-example names", async () => {
    const workspace = useWorkspace(bridge(tree));
    await workspace.boot();
    await tick();

    expect(workspace.state.selectedPath).toBe("code/ddpm.py");
    // The tree lists ddpm.py first; it must win as the first file, not because
    // of its name. A project whose first file is not ddpm.py keeps that file.
    expect(workspace.state.openPaths).toEqual(["code/ddpm.py"]);
    expect(workspace.state.theoryPath).toBe("theory/ddpm.md");
    expect(workspace.state.experimentPath).toBe("experiments/README.md");
  });

  it("does not jump to code/ddpm.py when another file is first", async () => {
    const reordered: ProjectTree = {
      truncated: false,
      entries: [
        { path: "code/aaa.py", kind: "file", size: 1 },
        { path: "code/ddpm.py", kind: "file", size: 1 },
        { path: "theory/aaa.md", kind: "file", size: 1 },
        { path: "theory/ddpm.md", kind: "file", size: 1 },
        { path: "experiments/aaa.txt", kind: "file", size: 1 },
        { path: "experiments/README.md", kind: "file", size: 1 },
      ],
    };
    const workspace = useWorkspace(bridge(reordered));
    await workspace.boot();
    await tick();

    expect(workspace.state.selectedPath).toBe("code/aaa.py");
    expect(workspace.state.openPaths).toEqual(["code/aaa.py"]);
    expect(workspace.state.theoryPath).toBe("theory/aaa.md");
    expect(workspace.state.experimentPath).toBe("experiments/aaa.txt");
  });

  it("prefers the shallow file over a nested file listed earlier", async () => {
    const nested: ProjectTree = {
      truncated: false,
      entries: [
        { path: "code/tests/test_main.py", kind: "file", size: 1 },
        { path: "code/main.py", kind: "file", size: 1 },
        { path: "theory/appendix/details.md", kind: "file", size: 1 },
        { path: "theory/notes.md", kind: "file", size: 1 },
        { path: "experiments/trials/run_trial.py", kind: "file", size: 1 },
        { path: "experiments/run.py", kind: "file", size: 1 },
      ],
    };
    const workspace = useWorkspace(bridge(nested));
    await workspace.boot();
    await tick();

    // The tree lists the nested files first; each group root file must win.
    expect(workspace.state.selectedPath).toBe("code/main.py");
    expect(workspace.state.openPaths).toEqual(["code/main.py"]);
    expect(workspace.state.theoryPath).toBe("theory/notes.md");
    expect(workspace.state.experimentPath).toBe("experiments/run.py");
  });

  it("restores the remembered tab and theory document", async () => {
    writeEditorTabs(ROOT, {
      openPaths: ["code/ddpm.py"],
      selectedPath: "code/ddpm.py",
    });
    rememberTheoryPath(ROOT, "theory/ddpm.md");

    const workspace = useWorkspace(bridge(tree));
    await workspace.boot();
    await tick();

    expect(workspace.state.openPaths).toEqual(["code/ddpm.py"]);
    expect(workspace.state.selectedPath).toBe("code/ddpm.py");
    expect(workspace.state.theoryPath).toBe("theory/ddpm.md");
  });
});
