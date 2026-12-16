import {describe,expect,it} from "vitest";
import {planDraft,selectedParts,type DraftPart} from "../draftGroups";
import {groupState} from "../revisionGroup";
import type {Revision} from "../researchHistory";
const edits=["a","b","c","d"].map(name=>({linkId:name,file:"code/"+name+".py"}));
const files=edits.map(e=>e.file);
const parts=edits.map((e,i):DraftPart=>({title:"part "+i,links:[e.linkId],requires:[]}));
describe("complete, conservative draft partitions",()=>{
  it("treats missing declarations as one unit and never infers independence",()=>{
    expect(planDraft(edits)).toEqual([{files,links:["a","b","c","d"],titles:[]}]);
    expect(selectedParts(edits,undefined,[files[2]])).toBeUndefined();
    for(const bad of [[],parts.slice(1),[...parts,parts[0]],
      [{title:"lost",links:["a","b","c","d"],requires:["absent"]}],
      [{title:"self",links:["a","b","c","d"],requires:["b"]}]])
      expect(()=>planDraft(edits,bad)).toThrow();
  });
  it("combines transitive and cyclic dependencies, including a shared file",()=>{
    const chain=parts.map((g,i)=>({...g,requires:[["c"],["a"],["b"],[]][i]}));
    expect(planDraft(edits,chain).map(u=>u.files)).toEqual([files.slice(0,3),files.slice(3)]);
    expect(()=>selectedParts(edits,chain,[files[0],files[3]])).toThrow(/一起/);
    expect(selectedParts(edits,chain,[files[3]])).toEqual([chain[3]]);
    const overlap=edits.map((e,i)=>i===3?{...e,file:files[1]}:e);
    expect(planDraft(overlap,chain)).toHaveLength(1);
  });
});
describe("durable group evidence",()=>{
  it("distinguishes exact before, exact after, interrupted, edited and incomplete sets",()=>{
    const rows=files.map(path=>({path,group:{id:"x",files},before:"a",after:"b",status:"pending"} as Revision));
    const disk=new Map(files.map(f=>[f,"a"]));
    expect(groupState(rows,disk)).toBe("unchanged");
    disk.set(files[0],"b");
    expect(groupState(rows,disk)).toBe("mixed");
    for(const path of files)disk.set(path,"b");
    expect(groupState(rows,disk)).toBe("applied");
    expect(groupState(rows.slice(1),disk)).toBe("changed");
    disk.set(files[3],"outside");
    expect(groupState(rows,disk)).toBe("changed");
    disk.delete(files[3]);
    expect(groupState(rows,disk)).toBe("changed");
  });
});
