import { describe, it, expect, vi, afterEach } from "vitest";
import { revision } from "../researchHistory";
import { revisionGroup, reversedGroup, writeGroup } from "../revisionGroup";
import { localResearch } from "../researchStore";
import type { Bridge, ProjectInfo } from "../types";

const project = { root:"R" } as ProjectInfo;
function fixture(fail=false,external=false) {
  const files=["code/a.py","code/b.py"];
  const group={id:"g",files,links:["x","y"],deferred:[]};
  const rows=files.map(path=>({...revision(project,path,"old","new","paper",1,"agent"),group}));
  const disk=new Map(files.map(path=>[path,"old"]));
  const commits:string[][]=[];
  const record=vi.spyOn(localResearch,"putHistory").mockImplementation(async (_root, entries)=>{
    commits.push(entries.map(e=>(e as typeof rows[number]).status));
    return "";
  });
  const change=vi.fn(async (_root:string,path:string,before:string,after:string)=>{
    expect(record).toHaveBeenCalled();
    if (fail && path===files[1]) {
      if (external) disk.set(files[0],"local");
      throw new Error("interrupted");
    }
    if (disk.get(path)!==before) throw new Error("stale");
    disk.set(path,after);
  });
  const bridge={readProjectFile:async (path:string)=>({content:disk.get(path)}), applyAgentChange:change} as unknown as Bridge;
  return {rows,disk,change,commits,run:()=>writeGroup(bridge,"R",rows,()=>true),bridge};
}
afterEach(()=>{vi.restoreAllMocks();vi.unstubAllGlobals();});
describe("guarded review group",()=>{
  it("preflights later edits and duplicate paths before any write",async()=>{
    const {rows,disk,run,change}=fixture();
    disk.set(rows[1].path,"changed");
    await expect(run()).rejects.toThrow(/重新核对/);
    rows[1].path=rows[0].path.toUpperCase();
    await expect(run()).rejects.toThrow(/一次/);
    expect(change).not.toHaveBeenCalled();
  });
  it("saves the complete rollback set before the first write and compensates the first file",async()=>{
    const {run,disk,commits}=fixture(true);
    await expect(run()).rejects.toThrow("interrupted");
    expect([...disk.values()]).toEqual(["old","old"]);
    expect(commits).toEqual([["pending","pending"],["failed","failed"]]);
  });
  it("preserves an intervening external edit during compensation",async()=>{
    const {run,disk,commits}=fixture(true,true);
    await expect(run()).rejects.toThrow(/无法自动回退/);
    expect([...disk.values()]).toEqual(["local","old"]);
    expect(commits.at(-1)).toEqual(["pending","failed"]);
  });
  it("requires a complete group and compares all postimages on undo",async()=>{
    vi.stubGlobal("window",new EventTarget());
    const {rows,disk,run,bridge}=fixture();
    expect(await run()).toBe(true);
    expect(revisionGroup(rows[0],rows.slice(1))).toEqual([]);
    const revert=reversedGroup(project,revisionGroup(rows[0],rows));
    disk.set(rows[1].path,"later");
    await expect(writeGroup(bridge,"R",revert,()=>true)).rejects.toThrow(/已变化/);
    expect([...disk.values()]).toEqual(["new","later"]);
    disk.set(rows[1].path,"new");
    expect(await writeGroup(bridge,"R",revert,()=>true)).toBe(true);
    expect([...disk.values()]).toEqual(["old","old"]);
  });
});
