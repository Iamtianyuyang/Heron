import { expect, it } from "vitest";
import { WorkspaceRefreshError } from "../../lib/errors";
import type { Bridge } from "../../lib/types";
import { useWorkspace } from "../useWorkspace";

function bridge(overrides: Partial<Bridge> = {}): Bridge {
  return {
    mode: "tauri",
    getOpenProject: async () => null,
    getProjectTree: async () => ({ entries: [], truncated: false }),
    listRecentProjects: async () => [],
    ...overrides,
  } as unknown as Bridge;
}

it("reports a checked project-tree refresh failure while keeping the default swallow behavior", async () => {
  const workspace = useWorkspace(
    bridge({ getProjectTree: async () => { throw new Error("无法读取项目树"); } }),
  );
  workspace.state.project = { name: "Demo", root: "/work/demo" } as never;

  await expect(workspace.refresh({ throwOnError: true })).rejects.toMatchObject({
    name: "WorkspaceRefreshError",
    phase: "tree",
  });
  expect(workspace.state.error).toContain("无法读取项目树");

  workspace.state.error = null;
  await expect(workspace.refresh()).resolves.toBeUndefined();
  expect(workspace.state.error).toContain("无法读取项目树");
});

it("reports a checked selected-file reload failure with the file phase", async () => {
  const workspace = useWorkspace(
    bridge({
      getProjectTree: async () => ({
        entries: [{ path: "code/demo.py", kind: "file", size: 1 }], truncated: false,
      }),
      readProjectFile: async () => { throw new Error("无法读取文件"); },
    }),
  );
  workspace.state.project = { name: "Demo", root: "/work/demo" } as never;
  workspace.state.selectedPath = "code/demo.py";

  await expect(workspace.refresh({ throwOnError: true })).rejects.toBeInstanceOf(
    WorkspaceRefreshError,
  );
  expect(workspace.state.fileError).toContain("无法读取文件");
});
