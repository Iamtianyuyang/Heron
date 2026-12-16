import { afterEach,describe,expect,it,vi } from "vitest";
import { cardCopy } from "../cardSharing";
import { changePlan,checkSharedCards,inheritedCopies,modeFor,rememberCopies } from "../libraryCopies";
import { libraryLocation } from "../paperAdaptation";
import type { Paper } from "../paperLibrary";
import type { ProjectSnapshot,TheoryLinksView,TheoryRegion } from "../types";
import { localResearch } from "../researchStore";
import * as registry from "../theoryRegistrySave";

const id="a".repeat(64);
const path=libraryLocation(id);
const modes={r:"follow"} as const;
const manifest=(hash:string)=>({files:{[path]:hash}} as unknown as ProjectSnapshot);
function sample(){
  const anchor={text:"alpha",hash:"old"};
  const copy={id:"r",label:"alpha",summary:"first",review:"confirmed",updatedAt:"base",
    theory:{path,start:anchor,end:anchor}} as TheoryRegion;
  const master={...copy,theory:{...copy.theory,path:""},summary:"new"};
  const paper={id,cards:[master]} as Paper;
  const view={file:{regions:[copy],links:[{id:"keep"}]},warnings:[],skippedRecords:0} as unknown as TheoryLinksView;
  const base={r:cardCopy(copy)};
  return {copy,master,view,paper,base};
}
function setup(){
  const s=sample();
  const get=vi.spyOn(localResearch,"get").mockImplementation(async(table,key)=>{
    if(table==="library")return structuredClone(s.paper);
    if(Array.isArray(key))return structuredClone(key[0]==="card-mode"?modes:s.base);
  });
  const history=vi.spyOn(localResearch,"put").mockResolvedValue("ok");
  const write=vi.spyOn(registry,"saveTheoryRegistry").mockResolvedValue(true);
  const advance=vi.spyOn(localResearch,"putIfCurrent").mockResolvedValue(true);
  const check=(opening=true)=>checkSharedCards("root",id,s.view,()=>true,opening);
  return {...s,get,history,write,advance,check};
}
afterEach(()=>vi.restoreAllMocks());
describe("per-project copies of paper cards",()=>{
  it("defaults to review, follows only a confirmed one-sided change and can be pinned",()=>{
    const {master,copy,view,paper,base}=sample();
    const plan=()=>changePlan(paper,"root",view,base,modes);
    expect(modeFor(undefined,"r")).toBe("review");
    expect(changePlan(paper,"root",view,base,undefined).ready).toHaveLength(0);
    expect(changePlan(paper,"root",view,base,{r:"pin"})).toEqual({changes:[],ready:[]});
    expect(changePlan(paper,"root",view,{},modes).ready).toHaveLength(0);
    expect(plan().ready).toHaveLength(1);
    copy.summary="local";
    expect(plan().changes[0].state).toBe("两边均有修改");
    expect(plan().ready).toEqual([]);
    copy.summary="first";
    master.theory.start={...master.theory.start,hash:"moved"};
    expect(plan().ready).toEqual([]);
    master.muted=true;
    expect(plan().changes).toEqual([]);
  });
  it("forks only shared references, never silently advances an old snapshot",()=>{
    const {paper,base}=sample();
    const inherit=(snapshot?:ProjectSnapshot)=>inheritedCopies(paper,"root","new",base,modes,snapshot);
    expect(inherit()).toEqual({links:base,prefs:modes});
    expect(inherit(manifest(id))).toEqual({links:base,prefs:{r:"review"}});
    expect(inherit(manifest(id.slice(0,16)+"b".repeat(48)))).toBeUndefined();
    paper.scope={r:["root"]};
    expect(inherit()).toBeUndefined();
    paper.scope={r:["new"]};
    expect(inherit()).toBeUndefined();
    paper.scope={r:["root","new"]};
    expect(inherit()).toBeDefined();
    expect(inheritedCopies(paper,"root","new",{},modes)).toBeUndefined();
  });
  it("records the preimage and never changes source links, location or the project while reading",async()=>{
    const {check,copy,history,advance,write,base,view}=setup();
    expect(await check(false)).toBe(1);
    expect(write).not.toHaveBeenCalled();
    expect(await check()).toBe(0);
    expect(history).toHaveBeenCalledOnce();
    expect(history.mock.calls[0][2]).toMatchObject({project:base.r,direction:"follow"});
    expect(history.mock.invocationCallOrder[0]).toBeLessThan(write.mock.invocationCallOrder[0]);
    expect(write).toHaveBeenCalledWith({links:view.file.links,regions:[expect.objectContaining({
      theory:copy.theory,summary:"new",id:"r"})]},"root",view);
    expect(advance).toHaveBeenCalledWith("study",["library-copies","root",id],base,
      {r:expect.objectContaining({summary:"new"})});
    expect(copy.summary).toBe("first");
  });
  it("skips when an old association is absent, access was revoked, or the project changed",async()=>{
    const {check,get,write,paper,view,history}=setup();
    get.mockResolvedValueOnce(undefined);
    expect(await check()).toBe(0);
    expect(await checkSharedCards("root",id,view,()=>false,true)).toBe(0);
    history.mockImplementationOnce(async()=>{paper.scope={r:[]};return "ok";});
    expect(await check()).toBe(1);
    expect(write).not.toHaveBeenCalled();
    expect(await check()).toBe(0);
  });
  it("does not advance a stale baseline if the registry refuses the write",async()=>{
    const {check,write,advance,paper,master,base}=setup();
    write.mockResolvedValueOnce(false);
    expect(await check()).toBe(1);
    expect(advance).not.toHaveBeenCalled();
    advance.mockResolvedValueOnce(false);
    await expect(rememberCopies("root",paper,[master],{before:base})).rejects.toThrow(/共享基准/);
    expect(advance.mock.calls[0][2]).toBe(base);
  });
});

