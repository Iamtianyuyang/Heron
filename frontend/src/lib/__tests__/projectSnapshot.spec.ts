import {describe,it,expect,vi} from "vitest";
import type {Bridge,ProjectInfo,ProjectSnapshot,TheoryLinksView} from "../types";
import {compareFiles, freezeProject, prepareRollback, snapshotHash} from "../projectSnapshot";

const project={root:"X",codeRoots:["src","code"],branch:"main",dirty:true,revision:"0"} as ProjectInfo;
const view={path:"theory/links.yaml", hash:"sha256:old",exists:true} as TheoryLinksView;
const disk={revision:null,dirty:false,branch:null,bytes:222,id:"new",
  files:{"src/a.py":"newA","code/b.py":"newB","src/more.py":"newC","code/base.md":"newD","theory/links.yaml":"new"}} as ProjectSnapshot;
const saved={...disk,id:"old",files:{"src/a.py":"oldA","code/b.py":"oldB","src/gone.py":"oldC","code/base.md":"oldD","theory/links.yaml":"old"}} as ProjectSnapshot;
describe("project snapshots",()=>{
 it("matches the displayed links and saved file bytes before recording a milestone",async()=>{
   const bridge={captureProjectSnapshot:vi.fn().mockResolvedValue(saved)} as unknown as Bridge;
   await expect(freezeProject(bridge,project,view,{},()=>true)).rejects.toThrow(/草稿/);
   await expect(freezeProject(bridge,project,{...view,hash:"stale"},{},()=>false)).rejects.toThrow(/关联/);
   await expect(freezeProject(bridge,project,view,{"src/a.py":"stale"},()=>false)).rejects.toThrow(/a.py/);
   const ok={...saved,files:{...saved.files,"src/a.py":await snapshotHash("x")}};
   vi.mocked(bridge.captureProjectSnapshot!).mockResolvedValue(ok);
   await expect(freezeProject(bridge,project,view,{"src/a.py":"x"},()=>false)).resolves.toEqual(ok);
 });
 it("never overwrites current notes or silently deletes new sources",()=>{
   const rows=compareFiles(project,saved,disk);
   expect(rows.filter(r=>r.eligible).map(r=>r.path).sort()).toEqual(["code/b.py","src/a.py"]);
   expect(rows.find(r=>r.path==="src/gone.py")?.kind).toBe("仅在快照中");
   expect(rows.find(r=>r.path==="src/more.py")?.kind).toBe("后来新增");
   expect(rows.find(r=>r.path==="theory/links.yaml")?.kind).toBe("已变化");
 });
 it("pins both sides of a multi-file restore to the exact preview, with one undo group",async()=>{
   const bridge={readProjectFile:async(path:string)=>({content:"now"+path}),readSnapshotText:async(_:string,__:string,path:string)=>"was"+path} as unknown as Bridge;
   const snap=async(s:ProjectSnapshot,prefix:string)=>({...s,files: Object.fromEntries(await Promise.all(Object.keys(s.files).map(async p=>[p,await snapshotHash(prefix+p)])))});
   const base=await snap(saved,"was"), latest=await snap(disk,"now");
   const prepare=(paths:string[])=>prepareRollback(bridge,project,base,latest,paths,()=>false);
   const rows=await prepare(["src/a.py","code/b.py"]);
   expect(rows.map(r=>r.after)).toEqual(["wassrc/a.py","wascode/b.py"]);
   expect(rows[0].group?.id).toEqual(rows[1].group?.id);
   await expect(prepare(["theory/links.yaml"])).rejects.toThrow();
   await expect(prepare(["src/a.py","src/a.py"])).rejects.toThrow();
   latest.files["code/b.py"]="changed";
   await expect(prepare(["src/a.py","code/b.py"])).rejects.toThrow(/b.py/);
 });
});
