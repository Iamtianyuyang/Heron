import {describe,expect,it,vi} from "vitest";
import {archiveSources,decodeArchive,describeArchive,encodeArchive,prepareTransfer,readArchive} from "../researchTransfer";
import {type Revision} from "../researchHistory";
import {newTask} from "../researchTasks";
import {newGoal,newStep} from "../researchGoals";
import {snapshotHash} from "../projectSnapshot";
import type {Bridge,TheoryLinksView} from "../types";

const id="1".repeat(64);
const row={
  id:"prior",date:"2026-12-14",status:"saved",kind:"agent",paper:"theory/p.md",line:4,
  path:"code/start.py",before:"a",after:"b",git:{revision:null,branch:null,dirty:false},
  group:{id:"id",files:[],links:[],deferred:[],agent:{label:"other",fingerprint:"key",grantId:"private-grant"}}
} satisfies Revision;
describe("project transfer",()=>{
  it("keeps history, goals and tasks for reference but leaves out live grants",()=>{
    const task=newTask("paper.pdf");
    task.title="original task";
    const goal=newGoal("paper.pdf");
    goal.steps.push(newStep());
    const payload=encodeArchive(id,[row],[task],[goal]);
    const file=decodeArchive(payload.records);
    expect(payload.records).not.toContain("private-grant");
    expect(payload.summary).toEqual({history:1,tasks:1,goals:1});
    const sources=archiveSources(file,id);
    expect(sources).toHaveLength(3);
    expect(sources.every(r=>r.type==="history"&&r.id.startsWith("archive/"))).toBe(true);
    expect(sources.at(-1)?.text).toContain("-a\n+b");
    expect(encodeArchive(id,[],[],[],file).records).toBe(payload.records);
    const next=decodeArchive(encodeArchive(id,[],[],[goal],file).records);
    expect(describeArchive(next).goals).toBe(2);
    expect(row.group.agent.grantId).toBe("private-grant");
  });
  it("fails on incomplete and malformed history",()=>{
    expect(()=>encodeArchive(id,[{...row,status:"pending"}],[],[])).toThrow();
    expect(()=>decodeArchive('{"version":1,"sets":{}}')).toThrow();
    expect(()=>decodeArchive('{"version":0,"sets":[]}')).toThrow();
    expect(()=>decodeArchive(JSON.stringify({version:1,sets:[{snapshot:id,history:[{...row,group:undefined,path:1}],tasks:[],goals:[]}]}))).toThrow();
  });
  it("rejects a conflicting checksum",async()=>{
    const receipt={records:encodeArchive(id,[],[],[]).records,checksum:id,changed:true};
    const bridge={readArchiveRecords:vi.fn(async()=>receipt)} as unknown as Bridge;
    await expect(readArchive(bridge,"p")).rejects.toThrow(/校验/);
    receipt.checksum=await snapshotHash(receipt.records);
    await expect(readArchive(bridge,"p")).resolves.toMatchObject({changed:true});
  });
  it("never previews a stale note, changed figure, changed links or unsaved source",async()=>{
    const files:Record<string,string>={"theory/a.md":id,"code/a.py":id};
    const bridge={readArchiveRecords:vi.fn(async()=>null),captureProjectSnapshot:vi.fn(async()=>({id,files}))} as unknown as Bridge;
    const view={path:"theory/links.yaml",exists:false} as TheoryLinksView;
    const run=(dirty=false)=>prepareTransfer(bridge,"p",view,()=>dirty,"theory/a.md","saved");
    await expect(run(true)).rejects.toThrow(/未保存/);
    await expect(run()).rejects.toThrow(/文稿/);
    files["theory/a.md"]=await snapshotHash("saved");
    files[view.path]=id;
    await expect(run()).rejects.toThrow(/关联记录/);
    delete files[view.path];
    files["theory/media/figure-"+id+".jpg"]="0".repeat(64);
    await expect(run()).rejects.toThrow(/图片/);
    expect(bridge.captureProjectSnapshot).toHaveBeenCalledWith("p",true);
  });
});
