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

it("keeps the mounted reader and current editor when a new file is added",async()=>{
  let reads=0;
  const api=useWorkspace(bridge({
    getProjectTree: async()=>({
      entries:["code/a.py","code/b.py","papers/example.pdf"].map(path=>({path,kind:"file" as const,size:1})),
      truncated:false,
    }),
    readProjectFile:async path=>{ reads++; return {path,content:"old"}; },
    readProjectBinaryFile:async path=>{ reads++; return {path,base64:"AA=="}; },
  }));
  Object.assign(api.state,{
    project:{name:"Demo",root:"/work/demo"},selectedPath:"code/a.py",file:{path:"code/a.py",content:"draft"},
    theoryPath:"papers/example.pdf",theoryBinary:{path:"papers/example.pdf",base64:"QQ=="},
  });
  await api.refresh({sourceAdded:true,throwOnError:true});
  expect(reads).toBe(0);
  expect(api.state.file?.content).toBe("draft");
  expect(api.state.theoryBinary?.base64).toBe("QQ==");
  expect(api.state.tree?.entries).toHaveLength(3);
  await api.refresh({throwOnError:true});
  expect(reads).toBe(2);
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
