import {describe,expect,it,vi} from "vitest";
import type {ProjectInfo,ReviewPart} from "../types";
import {expandDependencies,importPaths} from "../implementationDependencies";
const path="code/model/train.py";
const call={local:"update",member:"step",module:"ops"};
const base:ReviewPart={level:0,name:"",start:1,end:2,fingerprint:"sha",references:[call]};
const roots=["code"];
describe("imported implementation evidence",()=>{
  it("skips absolute path ambiguity, invalid modules and traversal above the code root",()=>{
    const candidates=new Set(["code/ops.py","code/model/ops.py","code/model/ops.h","ops.py"]);
    const read=(module:string)=>importPaths(path,{...call,module},roots,candidates);
    expect(read("ops")).toEqual([]);
    expect(read(".ops")).toEqual(["code/model/ops.py"]);
    expect(read("..ops")).toEqual(["code/ops.py"]);
    for(const value of ["...ops","ops..fn","x/y","a\\b","./ops","x:alt"])expect(read(value)).toEqual([]);
    expect(importPaths("code/model/x.c",{...call,module:"ops.h"},roots,candidates)).toEqual(["code/model/ops.h"]);
    expect(importPaths("code/model/x.c",{...call,module:"../ops.h"},roots,candidates)).toEqual([]);
  });
  it("only follows explicit references, stops at requested depth, reads each source once and never persists its contents",async()=>{
    const entries=["code/model/ops.py","code/model/loss.py"].map(path=>({path,size:100,kind:"file" as const}));
    const read=vi.fn(async (path:string)=>"private "+path);
    const api={
      getOpenProject:async()=>({root:"fixture",codeRoots:roots} as ProjectInfo),
      getProjectTree:async()=>({truncated:false,entries}),
      inspectMember:async(_ext:string,_text:string,member:string)=>[{...base,
        references:member==="step"?[{module:".loss",member:"fn",local:"fn"}]:[]}],
    };
    const run=(depth:number)=>expandDependencies(api,path,[base],depth,{read});
    expect(await run(0)).toHaveLength(1);
    expect(read).not.toHaveBeenCalled();
    expect(await run(1)).toMatchObject([{level:0},{level:1,member:"step",path:"code/model/ops.py"}]);
    expect(read).toHaveBeenCalledTimes(1);
    read.mockClear();
    const deep=await run(3);
    expect(deep.map(p=>p.level)).toEqual([0,1,2]);
    expect(JSON.stringify(deep)).not.toMatch(/private|references/);
    expect(read).toHaveBeenCalledTimes(2);
  });
});
