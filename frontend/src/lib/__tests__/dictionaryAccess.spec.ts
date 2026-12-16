import {it,expect,vi} from "vitest";
import {dictionaryPreview,exactTerms} from "../dictionaryAccess";
import {selectedRows} from "../knowledgeAccess";
import type {Query} from "../mcpChannel";
import type {Definition} from "../matchTable";
import type {Bridge,TheoryRegion} from "../types";

const term:Definition={id:"1",symbol:"τ",variable:"t",dimensions:"scalar",meaning:"current step",scope:"private",paper:"papers/a.md",ids:["a"]};
const card={id:"a",label:"private note",review:"confirmed",muted:false,theory:{path:term.paper}} as TheoryRegion;
const q:Query={id:"ticket",method:"keyword",text:"t",regionId:"a",expires:Date.now()+120000};
it("requires an exact, explicit, active binding inside this paper and never exports the scope",()=>{
  const records=[term,{...term,id:"b",paper:"papers/b.md"},{...term,id:"c",ignored:["a"]},
    {...term,id:"d",ids:["other"],policy:"inherit" as const}];
  const result=exactTerms(records,card,"t");
  expect(result).toEqual(exactTerms(records,card,"τ"));
  expect(selectedRows(result,["1"])).toEqual([{title:"τ ↔ t · scalar",text:"current step"}]);
  for(const value of ["T","tau","current","private",""]){
    expect(exactTerms(records,card,value)).toEqual([]);
  }
  expect(exactTerms(records,{...card,muted:true},"t")).toEqual([]);
  expect(exactTerms(records,{...card,review:"candidate" as TheoryRegion["review"]},"t")).toEqual([]);
  expect(()=>exactTerms([term,term],card,"t")).toThrow("重复");
  expect(()=>exactTerms([{...term,meaning:"a".repeat(8193)}],card,"τ")).toThrow("过长");
});
it("binds preview to ticket, project, registry, bytes and released fields",async()=>{
  let root="test",hash="hash",content="paper";
  const read=vi.fn(async()=>[term]);
  const api={getOpenProject:async()=>({root}),loadTheoryLinks:async()=>({exists:true,hash,file:{regions:[card]}}),
    readProjectFile:async(path:string)=>({path,content})} as unknown as Bridge;
  const version=async(query=q)=> (await dictionaryPreview(api,"test",query,read)).version;
  const original=await version();
  expect(await version()).toEqual(original);
  expect(await version({...q,id:"next"})).not.toEqual(original);
  content+=" text";
  expect(await version()).not.toEqual(original);
  content="paper";hash="new";
  expect(await version()).not.toEqual(original);
  hash="hash";
  read.mockResolvedValueOnce([{...term,meaning:"different"}]);
  expect(await version()).not.toEqual(original);
  read.mockClear();
  await expect(version({...q,regionId:"other"})).rejects.toThrow();
  await expect(version({...q,method:"semantic"})).rejects.toThrow();
  root="other";
  await expect(version()).rejects.toThrow();
  expect(read).not.toHaveBeenCalled();
});
